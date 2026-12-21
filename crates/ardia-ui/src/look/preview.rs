use ardia_theme::{LookSource, ProfileColor, Theme};
use gpui::Hsla;

use super::Look;
use crate::primitives::theme_bridge::hsla;

impl Look {
    pub(crate) fn preview_chrome(
        &self,
        state: &ardia_state::BrowserState,
        cx: &gpui::App,
        cached: &mut Option<Box<Look>>,
    ) {
        let Some((profile, draft, shown)) = self.key.profile.as_ref().and_then(|profile| {
            if self.key.incognito {
                return None;
            }
            let (draft, shown) = crate::theme_editor::LiveTheme::preview(profile.id.as_str(), cx)?;
            Some((profile, draft, shown))
        }) else {
            *cached = None;
            return;
        };
        let adaptive = state.settings.adapt_text_to_color;
        let tint = shown.look.look.opaque_tint(shown.dark);
        let matches = |look: &Look| {
            look.dark == shown.dark
                && (!adaptive || (look.theme.custom.is_some() && look.theme.window_tint == tint))
        };
        if matches(self) {
            *cached = None;
            return;
        }
        if cached
            .as_deref()
            .is_some_and(|look| look.key.same(&self.key) && matches(look))
        {
            return;
        }
        let source = if state.settings.spaces_follow_appearance {
            LookSource::App
        } else {
            LookSource::Own
        };
        let mut theme = Theme::custom_shown(draft, profile.color.preset(), shown, source, adaptive);
        if self.high_contrast {
            theme = theme.high_contrast();
        }
        *cached = Some(Box::new(Self::with_theme(
            state,
            self.key.clone(),
            theme,
            false,
        )));
    }

    pub fn profile_accent(&self) -> Hsla {
        hsla(
            self.key
                .profile
                .as_ref()
                .map_or(ProfileColor::Plum.spec().swatch, |profile| {
                    ardia_theme::profile_accent(profile.look())
                }),
        )
    }

    pub fn theme_in(&self, dark: bool) -> Theme {
        let (color, custom) = self
            .key
            .profile
            .as_ref()
            .map_or((ProfileColor::Plum, None), |profile| {
                (profile.color.preset(), profile.theme.as_ref())
            });
        Theme::for_profile(
            color,
            custom,
            dark,
            LookSource::Utility,
            self.key.settings.adapt_text_to_color,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::UiHost as _;
    use ardia_state::actions::{Action, ProfilePatch};
    use gpui::WindowAppearance;

    #[test]
    fn theme_previews_follow_the_profile_color_in_both_modes() {
        let host = crate::mock::MockUiHost::fresh();
        let tints = |color: ProfileColor| {
            let profile = host.store().snapshot().last_active_profile();
            host.store()
                .dispatch(Action::UpdateProfile {
                    profile,
                    patch: ProfilePatch {
                        color: Some(color),
                        ..ProfilePatch::default()
                    },
                })
                .expect("the active profile takes the new color");
            let state = host.store().snapshot();
            let look = Look::new(&state, "", WindowAppearance::Dark);
            assert_eq!(look.theme_in(true).window_tint, look.theme.window_tint);
            assert_eq!(look.profile_accent(), hsla(color.spec().swatch));
            [false, true].map(|dark| {
                let theme = look.theme_in(dark);
                assert_eq!(theme.dark(), dark);
                theme.window_tint[0]
            })
        };
        let blue = tints(ProfileColor::Blue);
        let green = tints(ProfileColor::Green);
        assert_ne!(blue[0], green[0]);
        assert_ne!(blue[1], green[1]);
    }
}
