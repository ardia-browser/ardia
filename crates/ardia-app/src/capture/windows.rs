use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_engine::{
    BrowserEngine, CaptureArea, CaptureFrame, CapturedImage, EngineError, EngineTabId, Reply,
};
use ardia_state::TabId;
use base64::Engine as _;
use gpui::RenderImage;
use serde_json::{Value, json};

use crate::capture::full_page::{BitmapTurn, page_picture};
use crate::capture::{PageCapture, PagePicture, copy_png_here, desktop_copy_reaches_clipboard};
use crate::coordinator::AppCoordinator;

pub(crate) static PAGES: AppCopies = AppCopies;

pub(crate) struct AppCopies;

const FRAME_DEADLINE: Duration = Duration::from_secs(5);
const SCROLL_DEADLINE: Duration = Duration::from_secs(1);
const SCALES: std::ops::RangeInclusive<f64> = 0.25..=16.0;

fn screen_scale(metrics: &Value) -> Option<f64> {
    let number = |at: &str| metrics.pointer(at).and_then(Value::as_f64);
    let css = number("/cssVisualViewport/clientWidth")?;
    let zoom = number("/cssVisualViewport/zoom")?;
    let scale = number("/visualViewport/clientWidth")? / (css * zoom);
    SCALES.contains(&scale).then_some(scale)
}

fn frame_of(png: &[u8], scale: f64, job: u64) -> Option<CaptureFrame> {
    let (width, height) = crate::capture::png_size(png)?;
    if width.checked_mul(height)? > 64 * 1024 * 1024 || !SCALES.contains(&scale) {
        return None;
    }
    let mut pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(CaptureFrame {
        frame: job,
        width,
        height,
        points_width: f64::from(width) / scale,
        points_height: f64::from(height) / scale,
        bgra: pixels.into_raw(),
    })
}

fn wheel_over_page(at: (f32, f32), delta: (f32, f32), zoom: f64) -> Value {
    let on_page = |points: f32| f64::from(points) / zoom;
    json!({
        "type": "mouseWheel",
        "x": on_page(at.0),
        "y": on_page(at.1),
        "deltaX": on_page(-delta.0),
        "deltaY": on_page(-delta.1),
    })
}

fn png_of(pixels: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        pixels,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .ok()?;
    Some(png)
}

fn cut_out(picture: &RenderImage, area: CaptureArea) -> Option<CapturedImage> {
    let size = picture.size(0);
    let (across, down) = (size.width.0.max(0) as u32, size.height.0.max(0) as u32);
    let within = |at: f64, most: u32| at.round().clamp(0.0, f64::from(most)) as u32;
    let (left, top) = (within(area.x, across), within(area.y, down));
    let right = within(area.x + area.width, across);
    let bottom = within(area.y + area.height, down);
    if right <= left || bottom <= top {
        return None;
    }
    let bgra = picture.bgra8_bytes(0)?;
    let row = across as usize * 4;
    let mut pixels = Vec::with_capacity((right - left) as usize * (bottom - top) as usize * 4);
    for line in bgra
        .chunks_exact(row)
        .take(bottom as usize)
        .skip(top as usize)
    {
        for [blue, green, red, alpha] in line[left as usize * 4..right as usize * 4]
            .as_chunks::<4>()
            .0
        {
            pixels.extend_from_slice(&[*red, *green, *blue, *alpha]);
        }
    }
    let (width, height) = (right - left, bottom - top);
    Some(CapturedImage {
        width,
        height,
        png: png_of(&pixels, width, height)?,
        copied: false,
    })
}

fn cut_png(picture: &Arc<RenderImage>, area: CaptureArea, bitmap: bool) -> Reply<PagePicture> {
    let picture = Arc::clone(picture);
    let (answer, reply) = Reply::channel();
    let started =
        crate::counted::thread_under("ardia-capture-cut", crate::counted::token(), move || {
            answer.send(
                cut_out(&picture, area)
                    .map(|image| page_picture(image.png, bitmap.then(BitmapTurn::wait)))
                    .ok_or_else(|| EngineError::bad_argument("the area is outside the frame")),
            );
        });
    if let Err(problem) = started {
        log::debug!("the capture wasn't cut out: {problem}");
    }
    reply
}

impl PageCapture for AppCopies {
    fn takes_frames(&self) -> bool {
        true
    }

    fn take_frame(
        &self,
        app: &AppCoordinator,
        tab: EngineTabId,
        job: u64,
    ) -> Reply<Option<CaptureFrame>> {
        let Some(engine) = app.engine() else {
            return Reply::err(EngineError::Unsupported("capture pages without an engine"));
        };
        let metrics = engine.devtools_call(
            tab,
            "Page.getLayoutMetrics",
            Some(json!({})),
            FRAME_DEADLINE,
        );
        let picture = engine.devtools_call(
            tab,
            "Page.captureScreenshot",
            Some(json!({ "format": "png", "fromSurface": true, "captureBeyondViewport": false, "optimizeForSpeed": true })),
            FRAME_DEADLINE,
        );
        let (answer, reply) = Reply::channel();
        let consent = crate::counted::token();
        app.spawn(async move {
            let scale = metrics.await.ok().as_ref().and_then(screen_scale);
            let data = picture
                .await
                .ok()
                .and_then(|reply| reply.get("data").and_then(Value::as_str).map(str::to_owned));
            let (Some(scale), Some(data)) = (scale, data) else {
                answer.send(Ok(None));
                return;
            };
            let started = crate::counted::thread_under("ardia-capture-frame", consent, move || {
                let png = base64::engine::general_purpose::STANDARD.decode(data.as_bytes());
                answer.send(Ok(png.ok().and_then(|png| frame_of(&png, scale, job))));
            });
            if let Err(problem) = started {
                log::debug!("the page's frame wasn't read: {problem}");
            }
        });
        reply
    }

    fn cut_frame(
        &self,
        app: &AppCoordinator,
        _: u64,
        picture: &Arc<RenderImage>,
        area: CaptureArea,
    ) -> Reply<CapturedImage> {
        let cut = cut_png(picture, area, self.wants_bitmap(app));
        let (answer, reply) = Reply::channel();
        let me = app.weak();
        app.spawn(async move {
            let picture = match cut.await {
                Ok(picture) => picture,
                Err(problem) => return answer.send(Err(problem)),
            };
            let Some(app) = me.upgrade() else { return };
            let wanted = Arc::new(());
            let copy = copy_png_here(
                &app,
                picture,
                PAGES.reaches_system_clipboard(&app),
                Arc::downgrade(&wanted),
            );
            drop(app);
            answer.send(copy.await);
        });
        reply
    }

    fn begin_copy(&self, _: &dyn BrowserEngine, _: EngineTabId, _: u64) -> bool {
        true
    }

    fn copy_is_live(&self, _: &dyn BrowserEngine, _: u64) -> bool {
        true
    }

    fn wants_bitmap(&self, app: &AppCoordinator) -> bool {
        self.reaches_system_clipboard(app)
    }

    fn copy_image(
        &self,
        app: &AppCoordinator,
        picture: PagePicture,
        _: (f64, f64),
        _: u64,
        wanted: Weak<()>,
    ) -> Reply<CapturedImage> {
        copy_png_here(app, picture, self.reaches_system_clipboard(app), wanted)
    }

    fn reaches_system_clipboard(&self, app: &AppCoordinator) -> bool {
        desktop_copy_reaches_clipboard(app.hidden_instance(), crate::boot::native_wayland_host())
    }

    fn forward_current_scroll(
        &self,
        app: &AppCoordinator,
        tab: &TabId,
        at: (f32, f32),
        delta: (f32, f32),
    ) {
        let zoom = app
            .store()
            .snapshot()
            .tab(tab.as_str())
            .map_or(1.0, |listed| listed.zoom);
        let (Some(engine), Some(tab)) = (app.engine(), app.engine_tab(tab)) else {
            return;
        };
        let scrolled = engine.devtools_call(
            tab,
            "Input.dispatchMouseEvent",
            Some(wheel_over_page(at, delta, zoom)),
            SCROLL_DEADLINE,
        );
        app.spawn(async move {
            if let Err(problem) = scrolled.await {
                log::debug!("the page under a capture didn't scroll: {problem}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics(css: f64, zoom: f64, device: f64) -> Value {
        json!({
            "cssVisualViewport": { "clientWidth": css, "zoom": zoom },
            "visualViewport": { "clientWidth": device },
        })
    }

    #[test]
    fn page_zoom_never_counts_as_the_screens_scale() {
        for (scale, zoom) in [(1.0, 1.0), (1.5, 1.0), (1.5, 1.25), (2.0, 0.5)] {
            let points = 900.0;
            let read = screen_scale(&metrics(points / zoom, zoom, points * scale)).unwrap();
            assert!((read - scale).abs() < 1e-9, "{read} for {scale} at {zoom}");
        }
        assert_eq!(screen_scale(&metrics(0.0, 1.0, 900.0)), None);
        assert_eq!(screen_scale(&metrics(900.0, 0.0, 900.0)), None);
        assert_eq!(screen_scale(&json!({})), None);
    }

    #[test]
    fn a_wheel_lands_where_the_pointer_is_on_a_zoomed_page() {
        let wheel = wheel_over_page((500.0, 300.0), (0.0, -100.0), 1.25);
        assert_eq!(
            wheel,
            json!({ "type": "mouseWheel", "x": 400.0, "y": 240.0, "deltaX": 0.0, "deltaY": 80.0 })
        );
    }

    #[test]
    fn a_frame_keeps_its_pixels_and_is_sized_in_points() {
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &[10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255],
            3,
            1,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        let first = frame_of(&png, 1.5, 7).unwrap();
        assert!(first.is_whole());
        assert_eq!((first.points_width, first.points_height), (2.0, 1.0 / 1.5));
        assert_eq!(first.bgra[..4], [30, 20, 10, 255]);
        assert_eq!(first.frame, 7);
        assert!(frame_of(b"not a png", 1.0, 8).is_none());
    }
    fn picture(width: u32, height: u32) -> RenderImage {
        let pixels = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([x as u8, y as u8, 7, 255])
        });
        RenderImage::new([image::Frame::new(pixels)])
    }

    fn area(x: f64, y: f64, width: f64, height: f64) -> CaptureArea {
        CaptureArea {
            x,
            y,
            width,
            height,
            points_width: width,
            points_height: height,
        }
    }

    #[test]
    fn a_cut_holds_exactly_the_chosen_pixels_with_their_colors_in_order() {
        let cut = cut_out(&picture(10, 8), area(3.0, 2.0, 4.0, 5.0)).unwrap();
        assert_eq!((cut.width, cut.height), (4, 5));
        let read = image::load_from_memory(&cut.png).unwrap().into_rgba8();
        assert_eq!(read.dimensions(), (4, 5));
        assert_eq!(read.get_pixel(0, 0).0, [7, 2, 3, 255]);
        assert_eq!(read.get_pixel(3, 4).0, [7, 6, 6, 255]);
    }

    #[test]
    fn a_cut_past_the_frame_keeps_what_is_inside_it() {
        let cut = cut_out(&picture(10, 8), area(-3.0, 6.0, 40.0, 40.0)).unwrap();
        assert_eq!((cut.width, cut.height), (10, 2));
        assert!(cut_out(&picture(10, 8), area(10.0, 0.0, 5.0, 5.0)).is_none());
        assert!(cut_out(&picture(10, 8), area(2.0, 2.0, 0.0, 5.0)).is_none());
    }
}
