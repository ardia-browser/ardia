use crate::color::RgbaColor;

const STEP: f64 = 0.01;
const MAX_STEPS: usize = 101;
const TINTED_LIGHT: (f64, f64) = (0.85, 0.95);
const MID_TONE: (f64, f64) = (0.3, 0.5);
const SHADED: (f64, f64) = (0.0, 0.5);
const SHADED_DARK: (f64, f64) = (0.0, 0.1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub tinted_light: RgbaColor,
    pub mid_tone: RgbaColor,
    pub shaded: RgbaColor,
    pub shaded_dark: RgbaColor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpaceInks {
    pub background: RgbaColor,
    pub background_extra: RgbaColor,
    pub title: RgbaColor,
    pub subtitle: RgbaColor,
    pub foreground_primary: RgbaColor,
    pub foreground_secondary: RgbaColor,
    pub foreground_tertiary: RgbaColor,
    pub focus: RgbaColor,
    pub hover: RgbaColor,
    pub cutout: RgbaColor,
    pub min_contrast: RgbaColor,
    pub max_contrast: RgbaColor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpacePalette {
    pub tones: Tones,
    pub light: SpaceInks,
    pub dark: SpaceInks,
}

impl SpacePalette {
    pub fn derive(base: RgbaColor) -> SpacePalette {
        let tones = Tones::derive(base);
        let Tones {
            tinted_light: a,
            mid_tone: b,
            shaded: c,
            shaded_dark: d,
        } = tones;
        let white = RgbaColor::WHITE;
        let black = RgbaColor::BLACK;
        let light = SpaceInks {
            background: over(d, 0.1, white, 1.0),
            background_extra: over(d, 0.01, white, 1.0),
            title: over(d, 0.3, black, 1.0),
            subtitle: over(d, 0.4, white, 1.0),
            foreground_primary: c,
            foreground_secondary: b,
            foreground_tertiary: a,
            focus: over(d, 0.5, white, 1.0),
            hover: over(d, 0.2, white, 1.0),
            cutout: a,
            min_contrast: a,
            max_contrast: d,
        };
        let dark = SpaceInks {
            background: over(d, 0.3, black, 1.0),
            background_extra: over(d, 0.15, black, 1.0),
            title: over(d, 0.15, white, 1.0),
            subtitle: over(a, 0.5, black, 1.0),
            foreground_primary: a,
            foreground_secondary: b,
            foreground_tertiary: c,
            focus: over(d, 0.65, white, 0.45),
            hover: over(d, 0.35, white, 0.2),
            cutout: d,
            min_contrast: d,
            max_contrast: a,
        };
        SpacePalette { tones, light, dark }
    }

    pub fn inks(&self, dark: bool) -> &SpaceInks {
        if dark { &self.dark } else { &self.light }
    }

    pub fn shown_as_display_p3(self) -> SpacePalette {
        SpacePalette {
            tones: self.tones,
            light: self.light.shown_as_display_p3(),
            dark: self.dark.shown_as_display_p3(),
        }
    }
}

pub fn shown_as_display_p3(color: RgbaColor) -> RgbaColor {
    color.display_p3_to_srgb().clamped()
}

impl SpaceInks {
    pub fn shown_as_display_p3(self) -> SpaceInks {
        let shown = shown_as_display_p3;
        SpaceInks {
            background: shown(self.background),
            background_extra: shown(self.background_extra),
            title: shown(self.title),
            subtitle: shown(self.subtitle),
            foreground_primary: shown(self.foreground_primary),
            foreground_secondary: shown(self.foreground_secondary),
            foreground_tertiary: shown(self.foreground_tertiary),
            focus: shown(self.focus),
            hover: shown(self.hover),
            cutout: shown(self.cutout),
            min_contrast: shown(self.min_contrast),
            max_contrast: shown(self.max_contrast),
        }
    }
}

impl Tones {
    pub fn derive(base: RgbaColor) -> Tones {
        let p3 = to_p3(base.opaque());
        let tone = |(lo, hi)| from_p3(within(p3, lo, hi));
        Tones {
            tinted_light: tone(TINTED_LIGHT),
            mid_tone: tone(MID_TONE),
            shaded: tone(SHADED),
            shaded_dark: tone(SHADED_DARK),
        }
    }
}

fn within(color: [f64; 3], lo: f64, hi: f64) -> [f64; 3] {
    let mut color = color;
    let start = luminance(color);
    let (step, done): (f64, fn(f64, f64) -> bool) = if start < lo {
        (STEP, |l, bound| l >= bound)
    } else if start > hi {
        (-STEP, |l, bound| l <= bound)
    } else {
        return color;
    };
    let bound = if step > 0.0 { lo } else { hi };
    for _ in 0..MAX_STEPS {
        if done(luminance(color), bound) {
            break;
        }
        let (h, s, l) = to_hsl(color);
        color = from_hsl(h, s, (l + step).clamp(0.0, 1.0));
    }
    color
}

fn luminance([r, g, b]: [f64; 3]) -> f64 {
    let channel = |v: f64| {
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

fn to_hsl([r, g, b]: [f64; 3]) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l <= 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if r == max {
        (g - b) / d
    } else if g == max {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h / 6.0).rem_euclid(1.0), s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> [f64; 3] {
    let q = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

const SRGB_TO_XYZ: [[f64; 3]; 3] = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175_0],
    [0.019_333_9, 0.119_192_0, 0.950_304_1],
];
const XYZ_TO_SRGB: [[f64; 3]; 3] = [
    [3.240_454_2, -1.537_138_5, -0.498_531_4],
    [-0.969_266_0, 1.876_010_8, 0.041_556_0],
    [0.055_643_4, -0.204_025_9, 1.057_225_2],
];
const P3_TO_XYZ: [[f64; 3]; 3] = [
    [0.486_570_9, 0.265_667_7, 0.198_217_3],
    [0.228_974_6, 0.691_738_5, 0.079_286_9],
    [0.0, 0.045_113_4, 1.043_944_4],
];
const XYZ_TO_P3: [[f64; 3]; 3] = [
    [2.493_496_9, -0.931_383_6, -0.402_710_8],
    [-0.829_489_0, 1.762_664_1, 0.023_624_7],
    [0.035_845_8, -0.076_172_4, 0.956_884_5],
];

fn decode(v: f64) -> f64 {
    let s = v.signum();
    let v = v.abs();
    s * if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(v: f64) -> f64 {
    let s = v.signum();
    let v = v.abs();
    s * if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn apply(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

fn to_p3(c: RgbaColor) -> [f64; 3] {
    let linear = [c.r, c.g, c.b].map(|v| {
        let v = f64::from(v);
        decode(if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        })
    });
    apply(&XYZ_TO_P3, apply(&SRGB_TO_XYZ, linear)).map(|v| encode(v).clamp(0.0, 1.0))
}

fn from_p3(c: [f64; 3]) -> RgbaColor {
    let [r, g, b] =
        apply(&XYZ_TO_SRGB, apply(&P3_TO_XYZ, c.map(decode))).map(|v| encode(v).clamp(0.0, 1.0));
    RgbaColor::new(r as f32, g as f32, b as f32, 1.0)
}

fn over(fg: RgbaColor, alpha: f64, bg: RgbaColor, bg_alpha: f64) -> RgbaColor {
    let out = alpha + bg_alpha * (1.0 - alpha);
    let mix = |f: f32, b: f32| {
        ((f64::from(f) * alpha + f64::from(b) * bg_alpha * (1.0 - alpha)) / out) as f32
    };
    RgbaColor::new(
        mix(fg.r, bg.r),
        mix(fg.g, bg.g),
        mix(fg.b, bg.b),
        out as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: RgbaColor, want: u32, what: &str) {
        let want = RgbaColor::hex(want);
        let [r, g, b, _] = got.to_u8();
        let [wr, wg, wb, _] = want.to_u8();
        for (a, w) in [(r, wr), (g, wg), (b, wb)] {
            assert!(
                a.abs_diff(w) <= 1,
                "{what}: got {:02X}{:02X}{:02X}, want {:02X}{:02X}{:02X}",
                r,
                g,
                b,
                wr,
                wg,
                wb
            );
        }
    }

    type Row = (&'static str, u32, u32);

    fn check(base: u32, tones: [u32; 4], rows: &[Row]) {
        let palette = SpacePalette::derive(RgbaColor::hex(base));
        let t = palette.tones;
        close(t.shaded, tones[0], "shaded");
        close(t.shaded_dark, tones[1], "shadedDark");
        close(t.mid_tone, tones[2], "midTone");
        close(t.tinted_light, tones[3], "tintedLight");
        for &(name, light, dark) in rows {
            let pick = |inks: &SpaceInks| match name {
                "background" => inks.background,
                "backgroundExtra" => inks.background_extra,
                "title" => inks.title,
                "subtitle" => inks.subtitle,
                "foregroundPrimary" => inks.foreground_primary,
                "foregroundSecondary" => inks.foreground_secondary,
                "focus" => inks.focus,
                "hover" => inks.hover,
                "cutoutColor" => inks.cutout,
                _ => unreachable!(),
            };
            close(
                pick(&palette.light),
                light,
                &format!("{base:06X} light {name}"),
            );
            close(
                pick(&palette.dark),
                dark,
                &format!("{base:06X} dark {name}"),
            );
        }
    }

    #[test]
    fn the_three_measured_spaces_come_out_within_one_step_per_channel() {
        check(
            0xF29BBB,
            [0xF29BBB, 0xAD1856, 0xF29BBB, 0xFDEBF1],
            &[
                ("background", 0xF7E8EE, 0x34071A),
                ("backgroundExtra", 0xFEFDFD, 0x1A040D),
                ("title", 0x34071A, 0xF3DCE6),
                ("subtitle", 0xDEA3BC, 0x7F7679),
                ("foregroundPrimary", 0xF29BBB, 0xFDEBF1),
                ("foregroundSecondary", 0xF29BBB, 0xF29BBB),
                ("focus", 0xD68BAB, 0xBD4577),
                ("hover", 0xEFD1DD, 0xC35784),
                ("cutoutColor", 0xFDEBF1, 0xAD1856),
            ],
        );
        check(
            0xA6729D,
            [0xA6729D, 0x754B6E, 0xB68BAE, 0xF3ECF2],
            &[
                ("background", 0xF1EDF0, 0x231721),
                ("backgroundExtra", 0xFEFDFE, 0x120B10),
                ("title", 0x231721, 0xEAE4E9),
                ("subtitle", 0xC8B7C5, 0x7A7679),
                ("foregroundPrimary", 0xA6729D, 0xF3ECF2),
                ("foregroundSecondary", 0xB68BAE, 0xB68BAE),
                ("focus", 0xBAA5B6, 0x906E8A),
                ("hover", 0xE3DBE2, 0x9A7C95),
                ("cutoutColor", 0xF3ECF2, 0x754B6E),
            ],
        );
        check(
            0xF2EAE4,
            [0xD2B5A0, 0x735137, 0xD2B5A0, 0xF4EDE7],
            &[
                ("background", 0xF1EEEB, 0x221811),
                ("backgroundExtra", 0xFEFDFD, 0x110C08),
                ("title", 0x221811, 0xEAE5E1),
                ("subtitle", 0xC7BAAF, 0x7A7674),
                ("foregroundPrimary", 0xD2B5A0, 0xF4EDE7),
                ("foregroundSecondary", 0xD2B5A0, 0xD2B5A0),
                ("focus", 0xB9A89B, 0x8E735E),
                ("hover", 0xE3DCD7, 0x99806D),
                ("cutoutColor", 0xF4EDE7, 0x735137),
            ],
        );
    }

    #[test]
    fn dark_selection_and_hover_keep_their_partial_alpha() {
        let palette = SpacePalette::derive(RgbaColor::hex(0xF29BBB));
        assert!((palette.dark.focus.a - 0.8075).abs() < 1e-4);
        assert!((palette.dark.hover.a - 0.48).abs() < 1e-4);
        assert_eq!(palette.light.focus.a, 1.0);
    }

    #[test]
    fn any_colour_gives_a_bounded_repeatable_palette() {
        let odd = [
            RgbaColor::new(f32::NAN, 0.5, 0.5, 1.0),
            RgbaColor::new(-3.0, 9.0, 0.2, 0.0),
            RgbaColor::BLACK,
            RgbaColor::WHITE,
            RgbaColor::hex(0x00FF00),
        ];
        for base in odd {
            let palette = SpacePalette::derive(base);
            assert_eq!(SpacePalette::derive(base), palette);
            let t = palette.tones;
            for c in [t.tinted_light, t.mid_tone, t.shaded, t.shaded_dark] {
                for v in [c.r, c.g, c.b] {
                    assert!((0.0..=1.0).contains(&v), "{base:?} {c:?}");
                }
            }
            assert!(luminance(to_p3(t.tinted_light)) >= 0.84);
            assert!(luminance(to_p3(t.shaded_dark)) <= 0.11);
        }
    }

    #[test]
    fn shown_as_display_p3_puts_arcs_own_numbers_on_a_p3_screen() {
        let shown = SpacePalette::derive(RgbaColor::hex(0xF29BBB)).shown_as_display_p3();
        let on_screen = |color: RgbaColor| color.srgb_to_display_p3().to_u8();
        let close = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1);
        assert!(close(
            on_screen(shown.dark.background),
            [0x34, 0x07, 0x1A, 255]
        ));
        assert!(close(
            on_screen(shown.light.background),
            [0xF7, 0xE8, 0xEE, 255]
        ));
        assert!(close(on_screen(shown.dark.title), [0xF3, 0xDC, 0xE6, 255]));
    }
}
