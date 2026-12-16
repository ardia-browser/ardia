use crate::content::load_fill::GLOW;
use gpui::Hsla;

pub const GLOW_CONTRAST_ON_DARK: f32 = 7.0;
pub const LIFT_STEP: f32 = 0.01;

fn theme_rgba(color: Hsla) -> ardia_theme::RgbaColor {
    let rgb = color.to_rgb();
    ardia_theme::RgbaColor::new(rgb.r, rgb.g, rgb.b, rgb.a)
}

pub fn glow_contrast(color: Hsla, backdrop: Hsla) -> f32 {
    let ground = theme_rgba(backdrop.opacity(1.0));
    let peak = GLOW.last().map_or(1.0, |stop| stop.1);
    theme_rgba(color.opacity(peak))
        .over(ground)
        .contrast_ratio(ground)
}

pub fn legible_on(color: Hsla, backdrop: Hsla) -> Hsla {
    if theme_rgba(backdrop.opacity(1.0)).is_light() {
        return color;
    }
    let mut lifted = color;
    while lifted.l < 1.0 && glow_contrast(lifted, backdrop) < GLOW_CONTRAST_ON_DARK {
        lifted.l = (lifted.l + LIFT_STEP).min(1.0);
    }
    lifted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swatch(color: ardia_theme::ProfileColor) -> Hsla {
        crate::primitives::theme_bridge::hsla(color.spec().swatch)
    }

    fn ground(hex: u32) -> Hsla {
        crate::primitives::theme_bridge::hsla(ardia_theme::RgbaColor::hex(hex))
    }

    #[test]
    fn the_glow_lifts_until_it_reads_on_dark_grounds_and_keeps_its_hue() {
        let plum = swatch(ardia_theme::ProfileColor::Plum);
        let dark_site = ground(0x121212);
        assert!(glow_contrast(plum, dark_site) < GLOW_CONTRAST_ON_DARK);
        let lifted = legible_on(plum, dark_site);
        assert!(glow_contrast(lifted, dark_site) >= GLOW_CONTRAST_ON_DARK);
        assert!((lifted.h - plum.h).abs() < 1e-4);
        assert!((lifted.s - plum.s).abs() < 1e-4);
        assert!(lifted.l > plum.l);
        for color in ardia_theme::ProfileColor::ALL {
            for hex in [0x000000, 0x121212, 0x1E1E1E, 0x202124, 0x2B2D31, 0x3A1F4D] {
                let dark = ground(hex);
                assert!(
                    glow_contrast(legible_on(swatch(color), dark), dark) >= GLOW_CONTRAST_ON_DARK,
                    "{color:?} on {hex:06X}"
                );
            }
        }
    }

    #[test]
    fn light_grounds_keep_the_profile_colour() {
        for color in ardia_theme::ProfileColor::ALL {
            for hex in [0xFFFFFF, 0xF5F5F7, 0xE8E3DD] {
                assert_eq!(legible_on(swatch(color), ground(hex)), swatch(color));
            }
        }
    }
}
