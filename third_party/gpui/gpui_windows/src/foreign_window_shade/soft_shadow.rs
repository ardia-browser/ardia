use gpui::{Bounds, DevicePixels, ForeignWindowShadow, Point, Rgba};
use windows::Win32::{
    Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{GetWindowRect, ULW_ALPHA, UpdateLayeredWindow},
};

const REACH: f32 = 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Area {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub(super) fn pack(self) -> isize {
        [self.left, self.top, self.width, self.height]
            .into_iter()
            .fold(0u64, |packed, side| {
                packed << 16 | side.clamp(0, i32::from(u16::MAX)) as u64
            }) as isize
    }

    pub(super) fn unpack(packed: isize) -> Option<Self> {
        let side = |shift: u32| (packed as u64 >> shift & 0xFFFF) as i32;
        (packed != 0).then(|| Self {
            left: side(48),
            top: side(32),
            width: side(16),
            height: side(0),
        })
    }
}

fn reached(shadow: &ForeignWindowShadow) -> [i32; 4] {
    let reach = (shadow.blur * REACH).ceil() as i32;
    let (from, size) = (shadow.bounds.origin, shadow.bounds.size);
    let (at, shown) = (shadow.mask.origin, shadow.mask.size);
    let across = |x: i32| x.clamp(at.x.0, at.x.0 + shown.width.0.max(0));
    let down = |y: i32| y.clamp(at.y.0, at.y.0 + shown.height.0.max(0));
    [
        across(from.x.0 - reach),
        down(from.y.0 - reach),
        across(from.x.0 + size.width.0 + reach),
        down(from.y.0 + size.height.0 + reach),
    ]
}

pub(super) fn trimmed(shadow: &ForeignWindowShadow) -> ForeignWindowShadow {
    let [left, top, right, bottom] = reached(shadow).map(DevicePixels);
    ForeignWindowShadow {
        mask: Bounds::from_corners(gpui::point(left, top), gpui::point(right, bottom)),
        ..*shadow
    }
}

pub(super) fn area_on(page: Bounds<DevicePixels>, shadows: &[ForeignWindowShadow]) -> Option<Area> {
    let [left, top, right, bottom] = shadows.iter().map(reached).reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })?;
    let (x, y) = (page.origin.x.0, page.origin.y.0);
    let left = (left - x).max(0);
    let top = (top - y).max(0);
    let width = (right - x).min(page.size.width.0) - left;
    let height = (bottom - y).min(page.size.height.0) - top;
    (width > 0 && height > 0).then_some(Area {
        left,
        top,
        width,
        height,
    })
}

fn erf(x: f32) -> f32 {
    let x = x.clamp(-10.0, 10.0) * std::f32::consts::FRAC_2_SQRT_PI;
    let square = x * x;
    let x = x + (0.24295 + (0.03395 + 0.0104 * square) * square) * (x * square);
    x / (1.0 + x * x).sqrt()
}

struct Blurred {
    center: [f32; 2],
    half: [f32; 2],
    inverse: f32,
    edge: f32,
    corner: f32,
    exponent: f32,
    scale: f32,
}

impl Blurred {
    fn new(shadow: &ForeignWindowShadow) -> Self {
        let at = shadow.bounds.origin;
        let width = shadow.bounds.size.width.0 as f32;
        let height = shadow.bounds.size.height.0 as f32;
        let spread = (shadow.blur * std::f32::consts::SQRT_2).max(1e-6);
        let inverse = 1.0 / spread;
        let edge = width.min(height);
        let rounded = |softness: f32| shadow.radius.hypot(softness * spread).min(0.5 * edge);
        let corner = rounded(2.0);
        let falloff = |side: f32| (-(0.5 * inverse * side).powi(2)).exp();
        let delta = 1.25 * spread * (falloff(width) - falloff(height));
        let adjusted = [width + delta.min(0.0), height - delta.max(0.0)];
        let peak = inverse * 0.5 * (adjusted[0].max(adjusted[1]) - 0.5 * shadow.radius);
        Self {
            center: [at.x.0 as f32 + width / 2.0, at.y.0 as f32 + height / 2.0],
            half: adjusted.map(|side| 0.5 * side - corner),
            inverse,
            edge,
            corner,
            exponent: 2.0 * corner / rounded(1.15).max(1e-6),
            scale: 0.5 * erf(peak),
        }
    }

    fn coverage(&self, x: f32, y: f32) -> f32 {
        let from = [
            (x - self.center[0]).abs() - self.half[0],
            (y - self.center[1]).abs() - self.half[1],
        ];
        let outside = from.map(|side| side.max(0.0));
        let distance = if outside[0] > 0.0 && outside[1] > 0.0 {
            (outside[0].powf(self.exponent) + outside[1].powf(self.exponent))
                .powf(1.0 / self.exponent)
        } else {
            outside[0] + outside[1]
        };
        let distance = distance + from[0].max(from[1]).min(0.0) - self.corner;
        self.scale * (erf(self.inverse * (self.edge + distance)) - erf(self.inverse * distance))
    }
}

fn hidden_columns(shadow: &ForeignWindowShadow, y: i32) -> std::ops::Range<i32> {
    let (from, size) = (shadow.caster.origin, shadow.caster.size);
    let corner = shadow.caster_radius.ceil() as i32;
    let row = y - from.y.0;
    if row < 0 || row >= size.height.0 {
        return 0..0;
    }
    let rounded = row < corner || row >= size.height.0 - corner;
    let inset = if rounded { corner } else { 0 };
    from.x.0 + inset..from.x.0 + size.width.0 - inset
}

pub(super) fn pixels(
    page: Point<DevicePixels>,
    area: Area,
    shadows: &[ForeignWindowShadow],
) -> Vec<u32> {
    let casts: Vec<(Blurred, [i32; 4], Rgba)> = shadows
        .iter()
        .map(|shadow| (Blurred::new(shadow), reached(shadow), shadow.color.into()))
        .collect();
    let left = page.x.0 + area.left;
    let top = page.y.0 + area.top;
    let mut out = Vec::with_capacity((area.width * area.height) as usize);
    for y in top..top + area.height {
        let hidden: Vec<_> = shadows
            .iter()
            .map(|shadow| hidden_columns(shadow, y))
            .collect();
        for x in left..left + area.width {
            if hidden.iter().any(|columns| columns.contains(&x)) {
                out.push(0);
                continue;
            }
            let mut mixed = [0.0f32; 4];
            for (blurred, [from, above, to, below], color) in &casts {
                if x < *from || x >= *to || y < *above || y >= *below {
                    continue;
                }
                let alpha = color.a * blurred.coverage(x as f32 + 0.5, y as f32 + 0.5);
                let over = [color.b * alpha, color.g * alpha, color.r * alpha, alpha];
                for (under, over) in mixed.iter_mut().zip(over) {
                    *under = over + *under * (1.0 - alpha);
                }
            }
            out.push(u32::from_le_bytes(
                mixed.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8),
            ));
        }
    }
    out
}

pub(super) fn paint(
    page: HWND,
    shade: HWND,
    area: Area,
    pixels: &[u32],
) -> windows::core::Result<()> {
    let mut place = RECT::default();
    unsafe { GetWindowRect(page, &mut place)? };
    let at = POINT {
        x: place.left + area.left,
        y: place.top + area.top,
    };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: area.width,
            biHeight: -area.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: u8::MAX,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let size = SIZE {
        cx: area.width,
        cy: area.height,
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        let memory = CreateCompatibleDC(None);
        let before = SelectObject(memory, bitmap.into());
        let painted = UpdateLayeredWindow(
            shade,
            None,
            Some(&at),
            Some(&size),
            Some(memory),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(memory, before);
        DeleteDC(memory).ok().ok();
        DeleteObject(bitmap.into()).ok().ok();
        painted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    fn bounds(left: i32, top: i32, width: i32, height: i32) -> Bounds<DevicePixels> {
        Bounds {
            origin: point(DevicePixels(left), DevicePixels(top)),
            size: size(DevicePixels(width), DevicePixels(height)),
        }
    }

    fn shadow(at: Bounds<DevicePixels>) -> ForeignWindowShadow {
        ForeignWindowShadow {
            bounds: at,
            caster: bounds(0, 0, 0, 0),
            mask: bounds(0, 0, 2000, 2000),
            radius: 12.0,
            caster_radius: 12.0,
            blur: 10.0,
            color: gpui::black().opacity(0.4),
        }
    }

    #[test]
    fn a_shadow_stays_on_its_page() {
        let page = bounds(100, 50, 800, 600);
        let near_corner = [shadow(bounds(700, 60, 180, 300))];
        assert_eq!(
            area_on(page, &near_corner),
            Some(Area {
                left: 570,
                top: 0,
                width: 230,
                height: 340
            })
        );
        assert_eq!(area_on(page, &[shadow(bounds(0, 0, 40, 10))]), None);
        assert_eq!(area_on(page, &[]), None);
    }

    #[test]
    fn an_area_survives_the_trip_through_its_window() {
        let area = Area {
            left: 3000,
            top: 0,
            width: 65000,
            height: 1,
        };
        assert_eq!(Area::unpack(area.pack()), Some(area));
        assert_eq!(Area::unpack(0), None);
    }

    #[test]
    fn a_shadow_is_darkest_under_its_shape_and_fades_out_evenly() {
        let page = bounds(0, 0, 400, 400);
        let shadows = [shadow(bounds(100, 100, 200, 200))];
        let area = area_on(page, &shadows).unwrap();
        let drawn = pixels(page.origin, area, &shadows);
        let alpha =
            |x: i32, y: i32| drawn[((y - area.top) * area.width + x - area.left) as usize] >> 24;
        assert_eq!(alpha(200, 200), 102);
        assert!((45..=57).contains(&alpha(100, 200)), "{}", alpha(100, 200));
        let fade: Vec<u32> = (70..=100).rev().map(|x| alpha(x, 200)).collect();
        assert!(fade.windows(2).all(|pair| pair[0] >= pair[1]), "{fade:?}");
        assert!(alpha(70, 200) <= 1);
        assert_eq!(alpha(90, 200), alpha(309, 200));
        assert_eq!(alpha(200, 90), alpha(200, 309));
        assert!(alpha(100, 100) < alpha(100, 200));
    }

    #[test]
    fn nothing_is_drawn_behind_the_shape_that_casts_the_shadow() {
        let page = bounds(0, 0, 400, 400);
        let caster = bounds(100, 80, 200, 200);
        let shadows = [ForeignWindowShadow {
            caster,
            ..shadow(bounds(100, 100, 200, 200))
        }];
        let area = area_on(page, &shadows).unwrap();
        let drawn = pixels(page.origin, area, &shadows);
        let alpha =
            |x: i32, y: i32| drawn[((y - area.top) * area.width + x - area.left) as usize] >> 24;
        assert_eq!([alpha(200, 180), alpha(100, 180), alpha(299, 180)], [0; 3]);
        assert!(alpha(200, 280) > 60, "just below it: {}", alpha(200, 280));
        assert!(alpha(100, 279) > 0, "its rounded corner stays covered");
        assert!(alpha(99, 180) > 0 && alpha(300, 180) > 0);
    }

    #[test]
    fn a_shadow_ends_where_its_menu_is_cut_off() {
        let page = bounds(0, 0, 400, 400);
        let whole = shadow(bounds(100, 100, 200, 200));
        let cut = ForeignWindowShadow {
            mask: bounds(80, 0, 150, 180),
            ..whole
        };
        let area = area_on(page, &[whole]).unwrap();
        let full = pixels(page.origin, area, &[whole]);
        let drawn = pixels(page.origin, area, &[cut]);
        for (at, (full, drawn)) in full.iter().zip(&drawn).enumerate() {
            let x = area.left + at as i32 % area.width;
            let y = area.top + at as i32 / area.width;
            let inside = (80..230).contains(&x) && y < 180;
            assert_eq!(*drawn, if inside { *full } else { 0 }, "at {x}, {y}");
        }
        let gone = ForeignWindowShadow {
            mask: bounds(0, 390, 400, 10),
            ..whole
        };
        assert_eq!(area_on(page, &[gone]), None);
        let in_a_wider_window = ForeignWindowShadow {
            mask: bounds(0, 0, 3000, 2000),
            ..whole
        };
        assert_eq!(trimmed(&whole), trimmed(&in_a_wider_window));
        assert_ne!(trimmed(&whole), trimmed(&cut));
        assert_eq!(reached(&trimmed(&cut)), reached(&cut));
    }

    #[test]
    fn two_menus_far_apart_look_the_same_as_each_drawn_alone() {
        let page = bounds(0, 0, 600, 300);
        let pair = [
            shadow(bounds(60, 60, 120, 120)),
            shadow(bounds(400, 100, 120, 120)),
        ];
        let area = area_on(page, &pair).unwrap();
        let both = pixels(page.origin, area, &pair);
        for alone in &pair {
            let [left, top, right, bottom] = reached(alone);
            let drawn = pixels(page.origin, area, std::slice::from_ref(alone));
            for (at, (both, drawn)) in both.iter().zip(&drawn).enumerate() {
                let x = area.left + at as i32 % area.width;
                let y = area.top + at as i32 / area.width;
                if (left..right).contains(&x) && (top..bottom).contains(&y) {
                    assert_eq!(both, drawn, "at {x}, {y}");
                } else {
                    assert_eq!(*drawn, 0, "nothing past its reach at {x}, {y}");
                }
            }
        }
    }
}
