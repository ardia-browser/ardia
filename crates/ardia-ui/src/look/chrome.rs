use std::rc::Rc;

use ardia_state::BrowserState;
use ardia_theme::{LookSource, Theme};

use super::Look;
use crate::wallpaper::{Backdrop, paint};

impl Look {
    pub(super) fn set_ink(&mut self, state: &BrowserState, ink: Theme) {
        let mut tinted = Look::painted(state, self.key.clone(), ink);
        tinted.p.surface_dark = self.p.surface_dark;
        tinted.p.tooltip_fill = self.p.tooltip_fill;
        tinted.p.tooltip_text = self.p.tooltip_text;
        tinted.p.tooltip_ring = self.p.tooltip_ring;
        tinted.p.glass_panel_tint = self.p.glass_panel_tint;
        tinted.surface = Some(Rc::new(self.clone()));
        self.ink = Some(Rc::new(tinted));
    }

    pub(crate) fn sync_wallpaper(
        &mut self,
        state: &BrowserState,
        window: &str,
        background: Option<Backdrop>,
        paging: bool,
    ) -> bool {
        let tinted = background
            .as_ref()
            .is_some_and(|b| b.window_background && !paging);
        if self
            .wallpaper
            .as_ref()
            .map(|layer| (&layer.background, layer.tint.is_some()))
            == background.as_ref().map(|b| (b, tinted))
        {
            return false;
        }
        let mut theme = state.theme(
            window,
            self.key.system_dark,
            self.key.display.increase_contrast,
        );
        if let Some(custom) = background.as_ref().and_then(|b| b.theme.as_ref())
            && let Some(profile) = self.key.profile.as_ref()
        {
            let source = if state.settings.spaces_follow_appearance {
                LookSource::App
            } else {
                LookSource::Own
            };
            theme = Theme::custom(
                custom,
                profile.color.preset(),
                self.app_dark(state),
                source,
                state.settings.adapt_text_to_color,
            );
            if self.high_contrast {
                theme = theme.high_contrast();
            }
        }
        *self = Look::with_theme(state, self.key.clone(), theme, false);
        if let Some(background) = background {
            self.attach_wallpaper(state, background, tinted);
        }
        true
    }

    pub(super) fn attach_wallpaper(
        &mut self,
        state: &BrowserState,
        background: Backdrop,
        tinted: bool,
    ) {
        let tint = tinted.then(|| {
            let (ink, tint) = paint::chrome_theme(
                &self.theme,
                &background,
                self.key.display.reduce_transparency,
            );
            self.set_ink(state, ink);
            tint
        });
        self.wallpaper = Some(Rc::new(paint::Layer { background, tint }));
    }
}
