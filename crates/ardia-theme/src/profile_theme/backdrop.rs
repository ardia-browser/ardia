use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropTint {
    pub color: RgbaColor,
    pub alpha: f32,
    pub lightness: f32,
}

impl BackdropTint {
    pub fn new(color: RgbaColor, neutral: bool) -> Self {
        BackdropTint {
            color,
            alpha: if neutral {
                NEUTRAL_TINT_ALPHA
            } else {
                TINT_ALPHA
            },
            lightness: GRADIENT_LIGHTNESS_DELTA,
        }
    }

    pub fn opaque(&self, dark: bool, fill: BlurFill) -> [RgbaColor; 2] {
        let a = f64::from(self.alpha) * if dark { 0.5 } else { 0.75 };
        let under = if dark {
            fill.dark.map(|f| 0.6 * f64::from(f))
        } else {
            fill.light.map(|f| 0.8 * 255.0 + 0.2 * f64::from(f))
        };
        let top = self.color.to_u8_unrounded();
        let bottom = self.color.lightened(self.lightness).to_u8_unrounded();
        let over = |c: [f64; 3]| {
            let mix =
                |i: usize| ((a * c[i] + (1.0 - a) * under[i]).clamp(0.0, 255.0).round()) as u8;
            RgbaColor::rgb8(mix(0), mix(1), mix(2))
        };
        [over(top), over(bottom)]
    }
}

trait Unrounded {
    fn to_u8_unrounded(self) -> [f64; 3];
}

impl Unrounded for RgbaColor {
    fn to_u8_unrounded(self) -> [f64; 3] {
        [
            f64::from(self.r) * 255.0,
            f64::from(self.g) * 255.0,
            f64::from(self.b) * 255.0,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurFill {
    pub dark: [f32; 3],
    pub light: [f32; 3],
}

pub const INACTIVE_FILL: BlurFill = BlurFill {
    dark: [40.7, 33.1, 31.8],
    light: [235.0, 231.0, 230.0],
};
pub const NEUTRAL_FILL: BlurFill = BlurFill {
    dark: [68.4, 68.4, 68.4],
    light: [211.0, 211.0, 211.0],
};

pub fn tint_for_hue(swatch: RgbaColor, grey: bool) -> RgbaColor {
    let hsl = swatch.to_hsl();
    RgbaColor::from_hsl(
        color::Hsl {
            h: hsl.h,
            s: if grey { 0.0 } else { 0.36 },
            l: 0.527,
        },
        1.0,
    )
    .quantized()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VibrancyMaterial {
    PrivateDark,
    HudWindow,
}

impl VibrancyMaterial {
    pub const fn raw(self) -> i64 {
        match self {
            VibrancyMaterial::PrivateDark => 29,
            VibrancyMaterial::HudWindow => 13,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomBackdrop {
    pub colors: Vec<RgbaColor>,
    pub opacity: f32,
    pub base_alpha: f32,
    pub grain: f32,
    pub texture: ThemeTexture,
    pub appearance: ThemeMode,
    pub angle: f32,
}

impl CustomBackdrop {
    pub fn of(look: &ThemeLook, dark: bool, mode: ThemeMode) -> Self {
        CustomBackdrop {
            colors: look
                .stops
                .iter()
                .take(MAX_THEME_STOPS)
                .map(|s| s.color.to_rgba())
                .collect(),
            opacity: look.layer_alpha() as f32,
            base_alpha: look.underlay_alpha(dark) as f32,
            grain: look.grain_alpha() as f32,
            texture: look.texture,
            appearance: mode,
            angle: look.angle() as f32,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowTreatment {
    pub dark: bool,
    pub material: VibrancyMaterial,
    pub base_tint: RgbaColor,
    pub gradient: Option<[RgbaColor; 2]>,
    pub gradient_opacity: f32,
    pub custom: Option<CustomBackdrop>,
    pub content_fill: RgbaColor,
}

impl WindowTreatment {
    pub fn preset(tint: &BackdropTint, dark: bool) -> Self {
        let top = tint.color.with_alpha(tint.alpha);
        let bottom = tint.color.lightened(tint.lightness).with_alpha(tint.alpha);
        WindowTreatment {
            dark,
            material: if dark {
                VibrancyMaterial::PrivateDark
            } else {
                VibrancyMaterial::HudWindow
            },
            base_tint: tokens::dia(dark).window_background_base_tint,
            gradient: Some([top, bottom]),
            gradient_opacity: if dark { 0.5 } else { 0.75 },
            custom: None,
            content_fill: tokens::dia(dark).window_content_rebrand_tint,
        }
    }

    pub fn custom(backdrop: CustomBackdrop, dark: bool) -> Self {
        let base = if dark {
            RgbaColor::black(backdrop.base_alpha)
        } else {
            RgbaColor::white(backdrop.base_alpha)
        };
        WindowTreatment {
            dark,
            material: if dark {
                VibrancyMaterial::PrivateDark
            } else {
                VibrancyMaterial::HudWindow
            },
            base_tint: base,
            gradient: None,
            gradient_opacity: if dark { 0.5 } else { 0.75 },
            custom: Some(backdrop),
            content_fill: tokens::dia(dark).window_content_rebrand_tint,
        }
    }

    pub fn composite(&self, x: f32, y: f32, blur: RgbaColor) -> RgbaColor {
        let blur = blur.opaque();
        let based = self.base_tint.over(blur);
        if let Some(custom) = &self.custom {
            let colors: Vec<[f64; 4]> = custom
                .colors
                .iter()
                .map(|c| {
                    [
                        f64::from(c.r),
                        f64::from(c.g),
                        f64::from(c.b),
                        f64::from(c.a),
                    ]
                })
                .collect();
            let [r, g, b] = arc_area(
                &colors,
                f64::from(custom.angle),
                f64::from(x.clamp(0.0, 1.0)),
                f64::from(y.clamp(0.0, 1.0)),
                1.0,
                1.0,
            );
            let layer =
                RgbaColor::new(r as f32, g as f32, b as f32, custom.opacity.clamp(0.0, 1.0));
            return layer.over(based);
        }
        match self.gradient {
            Some([top, bottom]) => {
                let at = top.mix(bottom, y.clamp(0.0, 1.0));
                at.with_alpha(at.a * self.gradient_opacity).over(based)
            }
            None => based,
        }
    }

    pub fn shaded(&self, shift: f32) -> WindowTreatment {
        let shift = if shift.is_finite() {
            shift.clamp(0.0, MAX_CHROME_SHIFT)
        } else {
            0.0
        };
        let base_cover = self.base_tint.a.clamp(0.0, 1.0);
        let layer_cover = match (&self.custom, self.gradient) {
            (Some(custom), _) => custom.opacity.clamp(0.0, 1.0),
            (None, Some([top, bottom])) => {
                ((top.a + bottom.a) / 2.0 * self.gradient_opacity).clamp(0.0, 1.0)
            }
            (None, None) => 0.0,
        };
        let cover = layer_cover + (1.0 - layer_cover) * base_cover;
        let step = if cover > 0.0 {
            (shift / cover).min(1.0)
        } else {
            0.0
        };
        let down = |c: RgbaColor| RgbaColor {
            r: (c.r - step).clamp(0.0, 1.0),
            g: (c.g - step).clamp(0.0, 1.0),
            b: (c.b - step).clamp(0.0, 1.0),
            a: c.a,
        };
        WindowTreatment {
            base_tint: down(self.base_tint),
            gradient: self.gradient.map(|[top, bottom]| [down(top), down(bottom)]),
            custom: self.custom.as_ref().map(|custom| CustomBackdrop {
                colors: custom.colors.iter().copied().map(down).collect(),
                ..custom.clone()
            }),
            ..self.clone()
        }
    }

    pub fn grain_opacity(&self, active: bool) -> f32 {
        let grain = self
            .custom
            .as_ref()
            .map_or(0.0, |c| c.grain.clamp(0.0, 1.0));
        grain * if active { 1.0 } else { INACTIVE_GRAIN }
    }
}
