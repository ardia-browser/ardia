use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BLENDFUNCTION, COLOR_HIGHLIGHT, ClientToScreen,
    CreateFontW, DEFAULT_CHARSET, DeleteObject, FW_SEMIBOLD, GetSysColor, GetTextExtentPoint32W,
    SelectObject, SetBkColor, SetTextColor, TextOutW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClientRect,
    GetWindow, GetWindowLongW, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::Point;
use crate::platform::windows_canvas::Canvas;

const STROKE: f64 = 4.;
const TILE: i32 = 128;

struct Panel {
    window: HWND,
    owner: HWND,
}

impl Panel {
    fn new(owner: HWND) -> Option<Self> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                owner,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if window.is_null() {
            return None;
        }
        Some(Self { window, owner })
    }

    fn show(&self, at: POINT, canvas: &Canvas) -> bool {
        let [w, h] = canvas.size();
        let size = SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            GetWindow(self.window, GW_OWNER) == self.owner
                && UpdateLayeredWindow(
                    self.window,
                    null_mut(),
                    &at,
                    &size,
                    canvas.dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0
                && (IsWindowVisible(self.window) != 0
                    || SetWindowPos(
                        self.window,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE
                            | SWP_NOOWNERZORDER
                            | SWP_NOZORDER
                            | SWP_SHOWWINDOW
                            | SWP_NOSIZE
                            | SWP_NOMOVE,
                    ) != 0)
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            if GetWindow(self.window, GW_OWNER) == self.owner {
                DestroyWindow(self.window);
            }
        }
    }
}

struct Trail {
    badge: Option<(&'static str, Panel)>,
    line: Panel,
    canvas: Option<Canvas>,
    color: [u8; 3],
    points: usize,
}

thread_local! {
    static TRAIL: RefCell<Option<Trail>> = const { RefCell::new(None) };
    static REVISION: Cell<u64> = const { Cell::new(0) };
}

fn accent() -> [u8; 3] {
    unsafe {
        let mut color = 0;
        let mut opaque = 0;
        if DwmGetColorizationColor(&mut color, &mut opaque) >= 0 {
            let [_, r, g, b] = color.to_be_bytes();
            [r, g, b]
        } else {
            let [r, g, b, _] = GetSysColor(COLOR_HIGHLIGHT).to_le_bytes();
            [r, g, b]
        }
    }
}

fn badge(title: &str, scale: f64) -> Option<Canvas> {
    let px = |n: f64| (n * scale).round() as i32;
    let (x, y) = (px(14.), px(7.));
    let text: Vec<u16> = title.encode_utf16().collect();
    let len = text.len() as i32;
    let measure = Canvas::new(1, 1)?;
    let mut size = SIZE::default();
    let mut canvas = unsafe {
        let font = CreateFontW(
            -px(15.),
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(ANTIALIASED_QUALITY),
            0,
            windows_sys::w!("Segoe UI"),
        );
        if font.is_null() {
            return None;
        }
        let old = SelectObject(measure.dc, font);
        let measured = GetTextExtentPoint32W(measure.dc, text.as_ptr(), len, &mut size);
        SelectObject(measure.dc, old);
        let painted = (|| {
            if measured == 0 {
                return None;
            }
            let mut canvas = Canvas::new((size.cx + 2 * x) as usize, (size.cy + 2 * y) as usize)?;
            canvas.pixels().fill(0);
            let old = SelectObject(canvas.dc, font);
            SetBkColor(canvas.dc, 0);
            SetTextColor(canvas.dc, 0x00ff_ffff);
            let ok = TextOutW(canvas.dc, x, y, text.as_ptr(), len);
            SelectObject(canvas.dc, old);
            (ok != 0).then_some(canvas)
        })();
        DeleteObject(font);
        painted?
    };
    let [width, height] = canvas.size();
    let radius = 8. * scale;
    for (index, pixel) in canvas.pixels().chunks_exact_mut(4).enumerate() {
        let x = index % width;
        let y = index / width;
        let dx = (radius - x.min(width - 1 - x) as f64 - 0.5).max(0.);
        let dy = (radius - y.min(height - 1 - y) as f64 - 0.5).max(0.);
        let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.);
        let white = f64::from(pixel[0]);
        let alpha = white + (255. - white) * 0.72;
        pixel[3] = (alpha * coverage).round() as u8;
    }
    Some(canvas)
}

fn line_bounds(points: &[Point], scale: f64, page: RECT) -> RECT {
    let pad = (STROKE * scale / 2.).ceil() as i32 + 1;
    let mut bounds = RECT {
        left: page.right,
        top: page.bottom,
        ..Default::default()
    };
    for point in points {
        let x = (point.x * scale).round() as i32;
        let y = (-point.y * scale).round() as i32;
        bounds.left = bounds.left.min(x - pad);
        bounds.top = bounds.top.min(y - pad);
        bounds.right = bounds.right.max(x + pad);
        bounds.bottom = bounds.bottom.max(y + pad);
    }
    let floor = |start: i32| start.max(0) / TILE * TILE;
    let ceil = |end: i32| (end + TILE - 1) / TILE * TILE;
    RECT {
        left: floor(bounds.left),
        top: floor(bounds.top),
        right: ceil(bounds.right).min(page.right),
        bottom: ceil(bounds.bottom).min(page.bottom),
    }
}

impl Trail {
    fn new(page: HWND) -> Option<Self> {
        let owner = unsafe { GetAncestor(page, GA_ROOT) };
        if owner.is_null() {
            return None;
        }
        Some(Self {
            badge: None,
            line: Panel::new(owner)?,
            canvas: None,
            color: accent(),
            points: 0,
        })
    }

    fn paint(
        &mut self,
        page: HWND,
        scale: f64,
        points: &[Point],
        title: Option<&'static str>,
    ) -> Option<()> {
        let mut client = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            if GetClientRect(page, &mut client) == 0 || ClientToScreen(page, &mut origin) == 0 {
                return None;
            }
        }
        let rect = line_bounds(points, scale, client);
        let size = [
            (rect.right - rect.left) as usize,
            (rect.bottom - rect.top) as usize,
        ];
        if self
            .canvas
            .as_ref()
            .is_none_or(|canvas| canvas.size() != size)
        {
            self.canvas = Some(Canvas::new(size[0], size[1])?);
        }
        let canvas = self.canvas.as_mut()?;
        let local = points.iter().map(|p| {
            [
                (p.x * scale) as f32 - rect.left as f32,
                (-p.y * scale) as f32 - rect.top as f32,
            ]
        });
        ardia_ui::gesture_trail::stroke_bgra(
            canvas.pixels(),
            size,
            local,
            self.color,
            (STROKE * scale) as f32,
        )?;
        let at = POINT {
            x: origin.x + rect.left,
            y: origin.y + rect.top,
        };
        if !self.line.show(at, canvas) {
            return None;
        }
        self.points = points.len();
        if self.badge.as_ref().map(|(name, _)| *name) != title {
            self.badge = title.and_then(|title| {
                let badge = badge(title, scale)?;
                let [width, height] = badge.size();
                let at = POINT {
                    x: origin.x + (client.right - width as i32) / 2,
                    y: origin.y + (client.bottom - height as i32) / 2,
                };
                let panel = Panel::new(self.line.window)?;
                panel.show(at, &badge).then_some((title, panel))
            });
        }
        Some(())
    }
}

pub(super) fn draw(page: HWND, scale: f64, points: &[Point], title: Option<&'static str>) {
    let revision = REVISION.get().wrapping_add(1);
    REVISION.set(revision);
    let Some(mut trail) = TRAIL.take().or_else(|| Trail::new(page)) else {
        return;
    };
    if trail.paint(page, scale, points, title).is_some() && REVISION.get() == revision {
        drop(TRAIL.replace(Some(trail)));
    }
}

pub(super) fn close() {
    REVISION.set(REVISION.get().wrapping_add(1));
    drop(TRAIL.take());
}

pub(crate) fn trail_report() -> Value {
    TRAIL.with_borrow(|trail| {
        let Some(trail) = trail else {
            return Value::Null;
        };
        let window = trail.line.window;
        let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
        json!({
            "window": window as usize,
            "parent": unsafe { GetWindow(window, GW_OWNER) } as usize,
            "title": trail.badge.as_ref().map(|(name, _)| *name),
            "points": trail.points,
            "canBecomeKey": style & WS_EX_NOACTIVATE == 0,
            "canBecomeMain": style & WS_EX_NOACTIVATE == 0,
            "ignoresMouseEvents": style & WS_EX_TRANSPARENT != 0,
            "visible": unsafe { IsWindowVisible(window) } != 0,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stroke_covers_the_pointer_at_fractional_scale_and_stays_inside_the_page() {
        let page = RECT {
            right: 520,
            bottom: 360,
            ..Default::default()
        };
        let points = [Point::new(220., -210.), Point::new(280., -220.)];
        let bounds = line_bounds(&points, 1.25, page);
        assert_eq!(
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
            [256, 256, 384, 360]
        );
        let points = [Point::new(100., -80.), Point::new(900., 210.)];
        let bounds = line_bounds(&points, 1.5, page);
        assert_eq!(
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
            [128, 0, 520, 128]
        );
    }

    #[test]
    fn a_badge_has_clear_corners_a_translucent_background_and_opaque_type() {
        let image = badge("Back", 1.5).unwrap();
        let pixels = image.bgra();
        assert_eq!(pixels[3], 0);
        let width = image.size()[0];
        assert_eq!(pixels[(width / 2) * 4 + 3], 184);
        assert!(pixels.chunks_exact(4).any(|p| p[3] == 255 && p[0] == 255));
    }
}
