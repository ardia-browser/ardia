//! `WindowBackgroundAppearance::Blurred` as Windows 11's own acrylic.
//!
//! Upstream blurs through the accent policy of `SetWindowCompositionAttribute`,
//! an undocumented Windows 10 API. It blurs what is behind the window but adds
//! none of acrylic's tint, luminosity or noise, so content drawn over it reads
//! only where whatever is behind the window happens to contrast with it: dark
//! text over a dark window behind disappears. Windows 11 22H2 (build 22621)
//! documents acrylic as a system backdrop, `DWMSBT_TRANSIENTWINDOW`, the
//! material its own menus and flyouts use, tinted for the light or dark theme.
//! Builds before it keep upstream's accent policy.
//!
//! A system backdrop stays on the window until something replaces it, so the
//! appearances that draw none (`Opaque`, `Transparent`) put it back to
//! `DWMSBT_AUTO`, the default. That also removes a Mica backdrop the window
//! had before, which upstream leaves in place.

use std::sync::OnceLock;

use gpui::WindowBackgroundAppearance;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DwmSetWindowAttribute,
    },
};

/// The first Windows build with `DWMWA_SYSTEMBACKDROP_TYPE`.
const SYSTEM_BACKDROP_BUILD: u32 = 22621;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum Blur {
    #[default]
    System,
    Clear,
    Acrylic(u8, u8),
}

impl Blur {
    pub(crate) fn from_spec(spec: Option<gpui::BackdropLayerSpec>) -> Self {
        let Some(spec) = spec else {
            return Self::System;
        };
        match spec.material_opacity {
            0.0 => Self::Clear,
            opacity if opacity < 1.0 => {
                let grey = spec.appearance.opaque_material().r;
                let alpha = (opacity * 255.0).round() as u8;
                Self::Acrylic((grey * 255.0).round() as u8, alpha.clamp(1, 254))
            }
            _ => Self::System,
        }
    }

    pub(crate) fn apply(self, hwnd: HWND) {
        use crate::window::set_window_composition_attribute as accent;
        match self {
            Self::System if has_system_backdrop() => {
                accent(hwnd, None, 0);
                set_system_backdrop(hwnd, DWMSBT_TRANSIENTWINDOW);
            }
            Self::System => accent(hwnd, Some((0, 0, 0, 0)), 4),
            Self::Clear => {
                clear(hwnd);
                accent(hwnd, None, 2);
            }
            Self::Acrylic(grey, alpha) => {
                clear(hwnd);
                accent(hwnd, Some((grey, grey, grey, alpha)), 4);
            }
        }
    }
}

/// Removes a system backdrop an earlier appearance set.
pub(crate) fn clear(hwnd: HWND) {
    if has_system_backdrop() {
        set_system_backdrop(hwnd, DWMSBT_AUTO);
    }
}

pub(crate) fn drawn_appearance(
    requested: WindowBackgroundAppearance,
) -> WindowBackgroundAppearance {
    supported_appearance(requested, has_system_backdrop())
}

fn supported_appearance(
    requested: WindowBackgroundAppearance,
    has_system_backdrop: bool,
) -> WindowBackgroundAppearance {
    match requested {
        WindowBackgroundAppearance::MicaBackdrop | WindowBackgroundAppearance::MicaAltBackdrop
            if !has_system_backdrop =>
        {
            WindowBackgroundAppearance::Opaque
        }
        _ => requested,
    }
}

fn set_system_backdrop(hwnd: HWND, backdrop: DWM_SYSTEMBACKDROP_TYPE) {
    // SAFETY: the attribute's value is a DWM_SYSTEMBACKDROP_TYPE, read for its size.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const _,
            std::mem::size_of_val(&backdrop) as u32,
        )
    };
    if let Err(error) = result {
        log::warn!(
            "Setting the system backdrop to {} failed: {error}",
            backdrop.0
        );
    }
}

/// Whether this Windows has `DWMWA_SYSTEMBACKDROP_TYPE`, asked once per process.
fn has_system_backdrop() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| {
        let mut version = unsafe { std::mem::zeroed() };
        let status = unsafe { windows::Wdk::System::SystemServices::RtlGetVersion(&mut version) };
        status.is_ok() && version.dwBuildNumber >= SYSTEM_BACKDROP_BUILD
    })
}

#[cfg(test)]
mod tests {
    use super::{Blur, supported_appearance};

    use gpui::WindowBackgroundAppearance::{
        Blurred, LiquidGlass, MicaAltBackdrop, MicaBackdrop, Opaque, Transparent,
    };

    #[test]
    fn window_material_opacity_switches_between_clear_tinted_and_system_blur() {
        for (appearance, grey) in [
            (gpui::BackdropAppearance::Dark, 41),
            (gpui::BackdropAppearance::Light, 235),
        ] {
            for (opacity, expected) in [
                (1.0, Blur::System),
                (0.58, Blur::Acrylic(grey, 148)),
                (0.0, Blur::Clear),
                (0.25, Blur::Acrylic(grey, 64)),
                (1.0, Blur::System),
            ] {
                let spec = gpui::BackdropLayerSpec {
                    appearance,
                    material_opacity: opacity,
                    ..Default::default()
                };
                assert_eq!(Blur::from_spec(Some(spec)), expected);
            }
        }
        assert_eq!(Blur::from_spec(None), Blur::System);
    }
    #[test]
    fn a_mica_request_without_a_system_backdrop_leaves_the_window_opaque() {
        for requested in [MicaBackdrop, MicaAltBackdrop] {
            assert_eq!(supported_appearance(requested, false), Opaque);
            assert_eq!(supported_appearance(requested, true), requested);
        }
        for requested in [Opaque, Transparent, Blurred, LiquidGlass] {
            assert_eq!(supported_appearance(requested, false), requested);
        }
    }
}
