use std::collections::HashMap;
use std::collections::TryReserveError;
use std::time::Duration;

use anyhow::Context as _;
use ardia_engine::CapturedImage;
use ardia_state::windows::ToastKind;
use ardia_state::{Action, TabId, WindowId};
use base64::Engine as _;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{PAGES, PageCapture as _, PagePicture};
use crate::coordinator::AppCoordinator;

pub const CAPTURING: &str = "Capturing the full page…";
pub const OF_PAGES: &str = "captures_of_pages";
const METRICS_DEADLINE: Duration = Duration::from_secs(2);
const PICTURE_DEADLINE: Duration = Duration::from_secs(20);
const MOST_PIXELS: f64 = 16_384.0;
const FEWEST_PER_CSS: f64 = 0.25;
const MOST_PER_CSS: f64 = 16.0;

pub struct Run {
    pub attempt: u64,
    pub window: WindowId,
    pub consent: crate::counted::Token,
    pub source: Option<super::save::CaptureSource>,
}

#[derive(Default)]
pub struct FullPages {
    runs: HashMap<TabId, Run>,
    progress: HashMap<WindowId, Progress>,
    last: u64,
}

#[derive(Default)]
struct Progress {
    pending: usize,
    sticky: Vec<u64>,
}

pub struct Finished {
    pub still_coming: usize,
    pub dismiss: Vec<u64>,
}

impl FullPages {
    pub fn begin(
        &mut self,
        tab: &TabId,
        window: &WindowId,
        consent: crate::counted::Token,
        source: Option<super::save::CaptureSource>,
    ) -> Option<(u64, bool)> {
        if self.runs.contains_key(tab) {
            return None;
        }
        self.last += 1;
        self.runs.insert(
            tab.clone(),
            Run {
                attempt: self.last,
                window: window.clone(),
                consent,
                source,
            },
        );
        let progress = self.progress.entry(window.clone()).or_default();
        progress.pending += 1;
        Some((self.last, progress.sticky.is_empty()))
    }

    pub fn is_running(&self, tab: &TabId) -> bool {
        self.runs.contains_key(tab)
    }

    pub fn is_current(&self, tab: &TabId, attempt: u64) -> bool {
        self.runs.get(tab).is_some_and(|run| run.attempt == attempt)
    }

    pub fn note_sticky(&mut self, window: &WindowId, toast: u64) {
        self.progress
            .entry(window.clone())
            .or_default()
            .sticky
            .push(toast);
    }

    pub fn finish(&mut self, tab: &TabId, attempt: u64) -> Option<(Run, Finished)> {
        self.end(tab, attempt)
    }

    fn end(&mut self, tab: &TabId, attempt: u64) -> Option<(Run, Finished)> {
        if !self.is_current(tab, attempt) {
            return None;
        }
        let run = self.runs.remove(tab)?;
        let window = run.window.clone();
        let progress = self.progress.entry(window.clone()).or_default();
        progress.pending = progress.pending.saturating_sub(1);
        let still_coming = progress.pending;
        let dismiss = if still_coming == 0 {
            std::mem::take(&mut progress.sticky)
        } else {
            Vec::new()
        };
        if still_coming == 0 {
            self.progress.remove(&window);
        }
        Some((
            run,
            Finished {
                still_coming,
                dismiss,
            },
        ))
    }

    pub fn drop_tab(&mut self, tab: &TabId) -> Option<(Run, Finished)> {
        let attempt = self.runs.get(tab)?.attempt;
        self.end(tab, attempt)
    }
}

pub fn still_coming_note(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("capturing 1 more page…".to_owned()),
        more => Some(format!("capturing {more} more pages…")),
    }
}

pub fn screenshot_params(metrics: &Value) -> Option<(Value, (f64, f64))> {
    let css_width = metrics.pointer("/cssContentSize/width")?.as_f64()?;
    let css_height = metrics.pointer("/cssContentSize/height")?.as_f64()?;
    let device_width = metrics.pointer("/contentSize/width")?.as_f64()?;
    let per_css = device_width / css_width;
    if !(css_width >= 1.0 && css_height >= 1.0 && css_height.is_finite())
        || !(FEWEST_PER_CSS..=MOST_PER_CSS).contains(&per_css)
    {
        return None;
    }
    let (height, scale) = if css_height > MOST_PIXELS {
        (MOST_PIXELS, 1.0 / per_css)
    } else {
        (css_height, (MOST_PIXELS / (css_height * per_css)).min(1.0))
    };
    let params = json!({
        "format": "png",
        "captureBeyondViewport": true,
        "fromSurface": true,
        "clip": { "x": 0, "y": 0, "width": css_width, "height": height, "scale": scale },
    });
    Some((params, (css_width, height)))
}

impl AppCoordinator {
    pub(crate) fn capture_full_page_in(&self, tab: &TabId) {
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !super::captures_page(&listed.url) {
            return;
        }
        let window = listed.window_id.clone();
        let (Some(engine), Some(engine_tab)) = (self.engine(), self.engine_tab(tab)) else {
            return;
        };
        let consent = crate::counted::token();
        let source = Some(super::save::CaptureSource {
            profile: listed.profile_id.clone(),
            url: listed.url.clone(),
        });
        let Some((attempt, first)) =
            self.bridge
                .lock()
                .capture
                .pages
                .begin(tab, &window, consent.clone(), source)
        else {
            return;
        };
        if self.bridge.lock().capture.tab_of(&window).as_ref() == Some(tab) {
            self.end_capture_in(&window);
        }
        ardia_telemetry::counts::add_for(consent.as_ref(), super::STARTED, 1);
        if !PAGES.begin_copy(engine.as_ref(), engine_tab, attempt) {
            self.full_page_done(tab, attempt, consent, None);
            return;
        }
        if first {
            let toast = self.capture_sticky_toast(
                &window,
                CAPTURING.to_owned(),
                super::COPIED_SYMBOL,
                None,
            );
            self.bridge.lock().capture.pages.note_sticky(&window, toast);
        }
        let metrics = engine.devtools_call(
            engine_tab,
            "Page.getLayoutMetrics",
            Some(json!({})),
            METRICS_DEADLINE,
        );
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let params = metrics.await.ok().as_ref().and_then(screenshot_params);
            let still_running = me
                .upgrade()
                .is_some_and(|me| me.bridge.lock().capture.pages.is_current(&tab, attempt));
            if !still_running {
                return;
            }
            let shot = match params {
                Some((params, points)) => {
                    let cover = engine.cover_page(engine_tab, false).await.ok().flatten();
                    if !PAGES.copy_is_live(engine.as_ref(), attempt)
                        || !me.upgrade().is_some_and(|me| {
                            me.bridge.lock().capture.pages.is_current(&tab, attempt)
                        })
                    {
                        if let Some(cover) = cover {
                            let _ = engine.uncover_page(engine_tab, cover, true);
                        }
                        engine.cancel_capture_copy(attempt);
                        return;
                    }
                    let reply = engine
                        .devtools_call(
                            engine_tab,
                            "Page.captureScreenshot",
                            Some(params),
                            PICTURE_DEADLINE,
                        )
                        .await;
                    if let Some(cover) = cover {
                        let _ = engine.uncover_page(engine_tab, cover, true);
                    }
                    reply
                        .ok()
                        .and_then(|reply| {
                            reply.get("data").and_then(Value::as_str).map(str::to_owned)
                        })
                        .map(|data| (data, points))
                }
                None => None,
            };
            let Some(me) = me.upgrade() else {
                return;
            };
            let Some((data, points)) = shot else {
                me.full_page_done(&tab, attempt, consent, None);
                return;
            };
            let weak = me.weak();
            let counted = consent.clone();
            let decoding = tab.clone();
            let wants_bitmap =
                PAGES.wants_bitmap(&me) && me.bridge.lock().capture.pages.is_current(&tab, attempt);
            let started =
                crate::counted::thread_under("ardia-capture-page", consent.clone(), move || {
                    let picture = decoded(&data, wants_bitmap);
                    if let Some(me) = weak.upgrade() {
                        me.post_under(counted.clone(), move |me| {
                            me.full_page_decoded(&decoding, attempt, counted, picture, points)
                        });
                    }
                });
            if started.is_err() {
                me.full_page_done(&tab, attempt, consent, None);
            }
        });
    }

    pub(crate) fn full_page_decoded(
        &self,
        tab: &TabId,
        attempt: u64,
        consent: crate::counted::Token,
        picture: Option<PagePicture>,
        points: (f64, f64),
    ) {
        if !self.bridge.lock().capture.pages.is_current(tab, attempt) {
            return;
        }
        let (Some(_), Some(picture)) = (self.engine(), picture) else {
            self.full_page_done(tab, attempt, consent, None);
            return;
        };
        let reply = PAGES.copy_image(self, picture, points, attempt);
        let me = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let copied = reply.await.ok();
            if let Some(me) = me.upgrade() {
                me.full_page_done(&tab, attempt, consent, copied);
            }
        });
    }

    fn full_page_done(
        &self,
        tab: &TabId,
        attempt: u64,
        consent: crate::counted::Token,
        copied: Option<CapturedImage>,
    ) {
        if let Some(engine) = self.engine() {
            engine.cancel_capture_copy(attempt);
        }
        let Some((run, finished)) = self.bridge.lock().capture.pages.finish(tab, attempt) else {
            return;
        };
        let window = run.window;
        for toast in finished.dismiss {
            let _ = self.dispatch_quietly(Action::DismissToast {
                window: window.clone(),
                id: toast,
            });
        }
        let note = still_coming_note(finished.still_coming);
        let failed = |problem: &str| match &note {
            Some(note) => format!("{problem}\n{}", capitalized(note)),
            None => problem.to_owned(),
        };
        let reaches = PAGES.reaches_system_clipboard(self);
        let (message, symbol, save, field) = match copied {
            Some(image) if reaches && !image.copied => {
                let save = self.keep_capture(&window, run.source, image.png);
                let message = failed(super::NOT_COPIED);
                (message, super::FAILED_SYMBOL, save, super::FAILED)
            }
            Some(image) => {
                let size = format!("{} × {}", image.width, image.height);
                let detail = note
                    .as_ref()
                    .map_or(size.clone(), |note| format!("{size} · {note}"));
                let save = self.keep_capture(&window, run.source, image.png);
                let copied = super::copied_message(reaches);
                (
                    format!("{copied}\n{detail}"),
                    super::COPIED_SYMBOL,
                    save,
                    OF_PAGES,
                )
            }
            None => {
                let message = failed(super::NOT_CAPTURED);
                (message, super::FAILED_SYMBOL, None, super::FAILED)
            }
        };
        ardia_telemetry::counts::add_for(consent.as_ref(), field, 1);
        if finished.still_coming > 0 {
            let toast = self.capture_sticky_toast(&window, message, symbol, save);
            self.bridge.lock().capture.pages.note_sticky(&window, toast);
        } else {
            self.capture_toast(&window, message, symbol, save);
        }
    }

    pub(crate) fn drop_full_page(&self, tab: &TabId) {
        let Some((run, finished)) = self.bridge.lock().capture.pages.drop_tab(tab) else {
            return;
        };
        if let Some(engine) = self.engine() {
            engine.cancel_capture_copy(run.attempt);
        }
        ardia_telemetry::counts::add_for(run.consent.as_ref(), super::CANCELLED, 1);
        for toast in finished.dismiss {
            let _ = self.dispatch_quietly(Action::DismissToast {
                window: run.window.clone(),
                id: toast,
            });
        }
    }

    pub(crate) fn capture_sticky_toast(
        &self,
        window: &WindowId,
        message: String,
        symbol: &str,
        action: Option<String>,
    ) -> u64 {
        let now = ardia_state::store::now_ms();
        let mut toast =
            ardia_ui::popovers::toast::toast(message, ToastKind::Info, action.as_deref(), now);
        toast.icon = Some(symbol.to_owned());
        toast.expires_at = None;
        let id = toast.id;
        let _ = self.dispatch_quietly(Action::PushToast {
            window: window.clone(),
            toast,
        });
        id
    }
}

pub(crate) fn decoded(data: &str, wants_bitmap: bool) -> Option<PagePicture> {
    let size = base64::decoded_len_estimate(data.len());
    let mut png = room_for_png(size, size)?;
    base64::engine::general_purpose::STANDARD
        .decode_vec(data, &mut png)
        .ok()?;
    let bitmap = wants_bitmap.then(|| bitmap_of(&png)).flatten();
    Some(PagePicture { png, bitmap })
}

static BITMAP: Mutex<(u64, Vec<u8>)> = Mutex::new((0, Vec::new()));

#[derive(Debug, PartialEq)]
pub struct PageBitmap(u64);

impl PageBitmap {
    fn reserve(size: usize, beside: usize) -> Result<Self, TryReserveError> {
        let mut held = BITMAP.lock();
        *held = (held.0 + 1, Vec::new());
        let _beside = spare_memory(beside)?;
        held.1.try_reserve_exact(size)?;
        Ok(Self(held.0))
    }

    fn with<R>(&self, run: impl FnOnce(&mut Vec<u8>) -> R) -> Option<R> {
        let mut held = BITMAP.lock();
        (held.0 == self.0).then(|| run(&mut held.1))
    }

    pub(super) fn take(self) -> Option<gpui::Image> {
        Some(gpui::Image {
            format: gpui::ImageFormat::Bmp,
            bytes: self.with(std::mem::take)?,
            id: self.0,
        })
    }
}

impl Drop for PageBitmap {
    fn drop(&mut self) {
        self.with(std::mem::take);
    }
}

pub(super) fn room_for_png(size: usize, needed: usize) -> Option<Vec<u8>> {
    if spare_memory(needed).is_err() {
        let mut held = BITMAP.lock();
        *held = (held.0 + 1, Vec::new());
    }
    let mut room = Vec::new();
    room.try_reserve_exact(size)
        .inspect_err(|error| log::error!("no memory for the captured picture: {error}"))
        .ok()?;
    Some(room)
}

pub(crate) fn bitmap_of(png: &[u8]) -> Option<PageBitmap> {
    bitmap_file(png)
        .inspect_err(|error| log::warn!("the capture is copied without a bitmap: {error}"))
        .ok()
}

fn bitmap_file(png: &[u8]) -> anyhow::Result<PageBitmap> {
    const TAKEN: &str = "another capture needed the memory";
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let header = decoder.read_header_info()?;
    anyhow::ensure!(!header.interlaced, "the picture is interlaced");
    let (width, height) = header.size();
    let row = (u64::from(width) * 3).next_multiple_of(4);
    let size = row.saturating_mul(u64::from(height)).saturating_add(54);
    let size = u32::try_from(size)?;
    let (row, whole) = (row as usize, size as usize);
    let bitmap = PageBitmap::reserve(whole, row * 64)?;
    for end in (0..whole).step_by(1 << 20).skip(1).chain([whole]) {
        bitmap.with(|file| file.resize(end, 0)).context(TAKEN)?;
    }
    let head = [
        (2, size),
        (10, 54),
        (14, 40),
        (18, width),
        (22, height),
        (26, 1 | 24 << 16),
        (34, size - 54),
    ];
    bitmap
        .with(|file| {
            file[..2].copy_from_slice(b"BM");
            for (at, value) in head {
                file[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        })
        .context(TAKEN)?;
    let mut reader = decoder.read_info()?;
    let samples = reader.output_color_type().0.samples();
    for start in (54..whole).step_by(row).rev() {
        let pixels = reader.next_row()?.context("the picture ends early")?.data();
        bitmap
            .with(|file| {
                let line = file[start..start + row].as_chunks_mut::<3>().0.iter_mut();
                for (to, from) in line.zip(pixels.chunks_exact(samples)) {
                    *to = match from {
                        [red, green, blue, ..] => [*blue, *green, *red],
                        _ => [from[0]; 3],
                    };
                }
            })
            .context(TAKEN)?;
    }
    Ok(bitmap)
}

fn spare_memory(bytes: usize) -> Result<Vec<u8>, TryReserveError> {
    let mut room = Vec::new();
    room.try_reserve_exact(bytes.saturating_add(1 << 20))?;
    Ok(room)
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str) -> TabId {
        TabId::new(id)
    }

    fn window() -> WindowId {
        WindowId::new("w1")
    }

    #[test]
    fn one_run_per_tab_and_only_the_first_in_a_window_shows_progress() {
        let mut pages = FullPages::default();
        let source = super::super::save::CaptureSource {
            profile: ardia_state::ProfileId::new("source-profile"),
            url: "https://source.example/page".to_owned(),
        };
        let (first, shows) = pages
            .begin(&tab("a"), &window(), None, Some(source))
            .unwrap();
        assert!(shows);
        pages.note_sticky(&window(), 10);
        assert!(pages.begin(&tab("a"), &window(), None, None).is_none());
        let (_, shows) = pages.begin(&tab("b"), &window(), None, None).unwrap();
        assert!(!shows);
        let (run, finished) = pages.finish(&tab("a"), first).unwrap();
        let source = run
            .source
            .expect("the original source is kept through completion");
        assert_eq!(source.profile.as_str(), "source-profile");
        assert_eq!(source.url, "https://source.example/page");
        assert_eq!(finished.still_coming, 1);
        assert!(finished.dismiss.is_empty());
    }

    #[test]
    fn the_last_result_in_a_window_dismisses_every_sticky_toast() {
        let mut pages = FullPages::default();
        let (a, _) = pages.begin(&tab("a"), &window(), None, None).unwrap();
        pages.note_sticky(&window(), 10);
        let (b, _) = pages.begin(&tab("b"), &window(), None, None).unwrap();
        pages.finish(&tab("a"), a).unwrap();
        pages.note_sticky(&window(), 11);
        let (_, finished) = pages.finish(&tab("b"), b).unwrap();
        assert_eq!(finished.still_coming, 0);
        assert_eq!(finished.dismiss, vec![10, 11]);
    }

    #[test]
    fn a_dropped_run_never_finishes_again() {
        let mut pages = FullPages::default();
        let (a, _) = pages.begin(&tab("a"), &window(), None, None).unwrap();
        assert_eq!(
            pages.drop_tab(&tab("a")).map(|(run, _)| run.attempt),
            Some(a)
        );
        assert!(pages.finish(&tab("a"), a).is_none());
        assert!(!pages.is_running(&tab("a")));
    }

    #[test]
    fn a_tall_page_is_scaled_down_to_fit_but_keeps_its_size_in_points() {
        let metrics = json!({ "cssContentSize": { "width": 900.0, "height": 3000.0 }, "contentSize": { "width": 1800.0, "height": 6000.0 } });
        let (params, points) = screenshot_params(&metrics).unwrap();
        assert_eq!(params["clip"]["scale"], 1.0);
        assert_eq!(params["clip"]["height"], 3000.0);
        assert_eq!(points, (900.0, 3000.0));
        let tall = json!({ "cssContentSize": { "width": 900.0, "height": 9430.0 }, "contentSize": { "width": 1800.0 } });
        let (params, points) = screenshot_params(&tall).unwrap();
        let scale = params["clip"]["scale"].as_f64().unwrap();
        assert!((scale - 16_384.0 / (9430.0 * 2.0)).abs() < 1e-9);
        assert_eq!(points, (900.0, 9430.0));
        let huge = json!({ "cssContentSize": { "width": 900.0, "height": 40_000.0 }, "contentSize": { "width": 1800.0 } });
        let (params, points) = screenshot_params(&huge).unwrap();
        assert_eq!(params["clip"]["scale"], 0.5);
        assert_eq!(params["clip"]["height"], 16_384.0);
        assert_eq!(points, (900.0, 16_384.0));
        for broken in [
            json!({ "cssContentSize": { "width": 0.0, "height": 10.0 }, "contentSize": { "width": 10.0 } }),
            json!({ "cssContentSize": { "width": 900.0, "height": 3000.0 } }),
            json!({ "cssContentSize": { "width": 900.0, "height": 3000.0 }, "contentSize": { "width": 90_000.0 } }),
        ] {
            assert!(screenshot_params(&broken).is_none());
        }
    }

    #[test]
    fn the_note_counts_the_pages_still_coming() {
        assert_eq!(still_coming_note(0), None);
        assert_eq!(still_coming_note(1).unwrap(), "capturing 1 more page…");
        assert_eq!(still_coming_note(2).unwrap(), "capturing 2 more pages…");
        assert_eq!(
            capitalized("capturing 1 more page…"),
            "Capturing 1 more page…"
        );
    }

    #[test]
    fn a_picture_becomes_a_plain_bottom_up_bitmap_with_padded_rows() {
        let pixels = (1..=6u8).flat_map(|at| [at, at + 10, at + 20, 255]);
        let picture = image::RgbaImage::from_raw(3, 2, pixels.collect()).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let text = base64::engine::general_purpose::STANDARD.encode(&png);

        let _alone = crate::capture::tests::ONE_BITMAP.lock();
        let made = decoded(&text, true).expect("a picture");
        assert_eq!(made.png, png);
        let bitmap = made.bitmap.and_then(PageBitmap::take).expect("a bitmap");
        assert_eq!(bitmap.format, gpui::ImageFormat::Bmp);
        let file = bitmap.bytes();
        let long = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        assert_eq!(&file[..2], b"BM");
        assert_eq!([long(2), long(10), long(14)], [78, 54, 40]);
        assert_eq!([long(18), long(22)], [3, 2]);
        assert_eq!(file[26..30], [1, 0, 24, 0]);
        assert_eq!([long(30), long(34)], [0, 24]);
        assert_eq!(
            file[54..],
            [
                24, 14, 4, 25, 15, 5, 26, 16, 6, 0, 0, 0, 21, 11, 1, 22, 12, 2, 23, 13, 3, 0, 0, 0,
            ]
        );

        assert!(decoded(&text, false).expect("a picture").bitmap.is_none());
        let broken = base64::engine::general_purpose::STANDARD.encode(&png[..40]);
        let broken = decoded(&broken, true).expect("the bytes are kept");
        assert_eq!(broken.png, png[..40]);
        assert!(broken.bitmap.is_none());
        assert!(decoded("not base64!", true).is_none());
    }

    fn png_with(color: png::ColorType, depth: png::BitDepth, width: u32, clear: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, 3);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if color == png::ColorType::Indexed {
            encoder.set_palette((0..48).map(|at| at * 5).collect::<Vec<u8>>());
        }
        if !clear.is_empty() {
            encoder.set_trns(clear.to_vec());
        }
        let row = (width as usize * color.samples() * depth as usize).div_ceil(8);
        let most = if color == png::ColorType::Indexed && depth == png::BitDepth::Eight {
            16
        } else {
            256
        };
        let bytes: Vec<u8> = (0..row * 3).map(|at| (at * 37 % most) as u8).collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&bytes).unwrap();
        writer.finish().unwrap();
        file
    }

    #[test]
    fn every_kind_of_picture_becomes_the_bitmap_the_image_crate_makes() {
        use png::{BitDepth, ColorType};
        let _alone = crate::capture::tests::ONE_BITMAP.lock();
        for (color, depth, clear) in [
            (ColorType::Rgb, BitDepth::Eight, &[][..]),
            (ColorType::Rgb, BitDepth::Eight, &[0, 0, 0, 37, 0, 74]),
            (ColorType::Rgba, BitDepth::Eight, &[]),
            (ColorType::Grayscale, BitDepth::Eight, &[]),
            (ColorType::Grayscale, BitDepth::One, &[]),
            (ColorType::GrayscaleAlpha, BitDepth::Eight, &[]),
            (ColorType::Indexed, BitDepth::Eight, &[]),
            (ColorType::Indexed, BitDepth::Four, &[0, 128, 255]),
        ] {
            for width in 1..=5 {
                let png = png_with(color, depth, width, clear);
                let picture = image::load_from_memory(&png).unwrap().into_rgb8();
                let mut expected = Vec::new();
                let encoder = image::codecs::bmp::BmpEncoder::new(&mut expected);
                picture.write_with_encoder(encoder).unwrap();
                let bitmap = bitmap_file(&png).unwrap().take().unwrap();
                let file = bitmap.bytes();
                assert_eq!(file, expected, "{color:?} {depth:?} {width} wide");
                let format = image::ImageFormat::Bmp;
                let read = image::load_from_memory_with_format(file, format).unwrap();
                assert_eq!(read.into_rgb8(), picture);
            }
        }
    }

    #[test]
    fn an_interlaced_picture_has_no_bitmap() {
        let mut png = crate::capture::tests::png_of(1, 1);
        crate::capture::tests::change_header(&mut png, 28, &[1]);
        assert!(image::load_from_memory(&png).is_ok());
        assert!(bitmap_of(&png).is_none());
    }

    #[test]
    fn memory_that_runs_out_is_an_error_and_not_the_end_of_the_app() {
        let _alone = crate::capture::tests::ONE_BITMAP.lock();
        assert!(PageBitmap::reserve(isize::MAX as usize, 0).is_err());
        assert!(room_for_png(isize::MAX as usize, 0).is_none());
        assert_eq!(room_for_png(3, 3), Some(Vec::new()));
    }

    #[test]
    fn only_the_newest_bitmap_is_held_and_it_gives_way_to_a_picture() {
        let _alone = crate::capture::tests::ONE_BITMAP.lock();
        let older = PageBitmap::reserve(3, 0).unwrap();
        let newer = PageBitmap::reserve(3, 0).unwrap();
        assert!(newer.with(|file| file.push(7)).is_some());
        assert!(older.with(|_| ()).is_none(), "an older one stops");
        assert_eq!(older.take(), None);
        assert_eq!(newer.take().unwrap().bytes, [7], "and leaves the newer one");

        let making = PageBitmap::reserve(3, 0).unwrap();
        assert!(room_for_png(3, isize::MAX as usize).is_some());
        assert!(making.with(|_| ()).is_none(), "it gives way");
        assert_eq!(BITMAP.lock().1.capacity(), 0);

        drop(PageBitmap::reserve(3, 0).unwrap());
        assert_eq!(BITMAP.lock().1.capacity(), 0, "a lost copy frees it");
    }
}
