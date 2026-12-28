use ardia_theme::Theme;
use ardia_theme::plugin_overlay::{WindowMaterial, WindowStyle};
use gpui::{Hsla, Window, WindowBackgroundAppearance};

use super::{BackdropDriver, FallbackBackdrop};
use crate::look::{Look, Palette};
use crate::primitives::theme_bridge::hsla;

pub(crate) fn window_style() -> WindowStyle {
    accessible_style(
        ardia_theme::plugin_overlay::window_style(),
        crate::look::glass_permitted(),
    )
}

pub(crate) fn accessible_style(style: WindowStyle, permitted: bool) -> WindowStyle {
    if permitted || style == WindowStyle::default() {
        style
    } else {
        WindowStyle {
            material: Some(WindowMaterial::Opaque),
            ..Default::default()
        }
    }
}

pub(crate) fn background_for(style: WindowStyle) -> WindowBackgroundAppearance {
    match style.material {
        None => crate::platform::current_chrome_background(),
        Some(WindowMaterial::Opaque) => WindowBackgroundAppearance::Opaque,
        Some(WindowMaterial::Transparent) => WindowBackgroundAppearance::Transparent,
        Some(WindowMaterial::Blurred) if style.backdrop_opacity == Some(0.0) => {
            WindowBackgroundAppearance::Transparent
        }
        Some(WindowMaterial::Blurred) => WindowBackgroundAppearance::Blurred,
    }
}

pub(crate) fn window_fills(theme: &Theme, p: &mut Palette, window: WindowStyle) -> Hsla {
    let tint = Hsla {
        a: 1.0,
        ..hsla(theme.window_tint[0])
    };
    let card = hsla(theme.roles.card);
    if window != WindowStyle::default() {
        p.card = if crate::look::glass_permitted() {
            card.opacity(window.chrome_opacity.unwrap_or(1.0))
        } else {
            tint.blend(card)
        };
    }
    tint.blend(card)
}

#[derive(Default)]
pub(crate) struct WindowBackground {
    host: Option<WindowBackgroundAppearance>,
}

impl WindowBackground {
    pub(crate) fn sync(&mut self, look: &Look, window: &Window) {
        use WindowBackgroundAppearance::{LiquidGlass, MicaAltBackdrop, MicaBackdrop};
        let current = window.background_appearance();
        if matches!(current, LiquidGlass | MicaBackdrop | MicaAltBackdrop) {
            self.host = Some(current);
        }
        let wanted = match look.window.material {
            Some(_) => background_for(look.window),
            None => self
                .host
                .unwrap_or_else(crate::platform::current_chrome_background),
        };
        if current != wanted {
            window.set_background_appearance(wanted);
        }
    }
}

impl BackdropDriver {
    pub fn sync_window(&mut self, look: &Look, window: &Window) {
        self.window_style = look.window;
        self.background.sync(look, window);
    }

    pub fn fallback_backdrop(&self, window: &Window) -> Option<FallbackBackdrop> {
        if window.composites_visual_effects() && self.window_style.material.is_none() {
            return None;
        }
        Some(FallbackBackdrop {
            material_opacity: match window.background_appearance() {
                WindowBackgroundAppearance::Opaque => 1.0,
                WindowBackgroundAppearance::Blurred if window.supports_window_blur() => 0.0,
                WindowBackgroundAppearance::Transparent | WindowBackgroundAppearance::Blurred => {
                    self.window_style.backdrop_opacity.unwrap_or(0.0)
                }
                _ => self.window_style.backdrop_opacity.unwrap_or(1.0),
            },
            spec: self.shown.or(self.target)?,
            gradients: self.gradients_shown.unwrap_or(self.gradients),
            active: crate::window::looks_active(window),
        })
    }
}
