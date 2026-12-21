use std::rc::Rc;
use std::sync::Arc;

use ardia_theme::profile_theme::{ThemeColor, ThemeMode, ThemeStop, pad_position};
use ardia_theme::{ProfileTheme, RgbaColor, ThemeLook, ThemeTexture};
use gpui::{App, IntoElement, RenderOnce, SharedString, Window};

use super::Change;
use crate::host::UiHost;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::wallpaper;

pub(crate) fn image_theme(colors: [u32; 2], dark: bool) -> ProfileTheme {
    let (ink, surface, contrast) = if dark {
        (RgbaColor::WHITE, RgbaColor::BLACK, 10.)
    } else {
        (RgbaColor::BLACK, RgbaColor::WHITE, 7.)
    };
    let mut stops = colors
        .map(|rgb| {
            let original = RgbaColor::hex(rgb);
            let readable = (0..=20)
                .map(|step| original.mix(surface, step as f32 / 20.).quantized())
                .find(|color| color.contrast_ratio(ink) >= contrast)
                .unwrap_or(surface);
            let color = ThemeColor::from_rgba(readable);
            let (x, y) = pad_position(color);
            ThemeStop { color, x, y }
        })
        .to_vec();
    stops.dedup();
    ProfileTheme {
        look: ThemeLook {
            stops,
            intensity: 1.,
            grain: 0.,
            texture: ThemeTexture::Grain,
            translucency: 0.,
            angle: None,
        },
        mode: if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        dark: None,
    }
}

#[derive(IntoElement)]
pub(super) struct ImageThemeButton {
    pub(super) subject: SharedString,
    pub(super) host: Arc<dyn UiHost>,
    pub(super) change: Change,
    pub(super) p: Palette,
}

impl RenderOnce for ImageThemeButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let active = window.use_keyed_state(self.subject.clone(), cx, |_, _| Rc::new(()));
        PushButton::new("theme-from-image", "Use colors from image…", &self.p)
            .selector("theme-from-image")
            .kind(ButtonKind::Link)
            .on_click(move |_, window, cx| {
                let host = self.host.clone();
                let Some(before) = host.store().snapshot().profile(&self.subject).cloned() else {
                    return;
                };
                let change = self.change.clone();
                let ticket = active.update(cx, |current, _| {
                    *current = Rc::new(());
                    Rc::downgrade(current)
                });
                wallpaper::pick(
                    window,
                    cx,
                    |bytes| {
                        wallpaper::photo::palette(&bytes)
                            .map(|(colors, dark)| image_theme(colors, dark))
                            .ok_or_else(|| anyhow::anyhow!("Unable to sample image colors"))
                    },
                    move |result, window, cx| {
                        let state = host.store().snapshot();
                        let Some(profile) = state.profile(before.id.as_str()) else {
                            return;
                        };
                        if ticket.upgrade().is_none()
                            || profile.color != before.color
                            || profile.theme != before.theme
                        {
                            return;
                        }
                        let Ok(mut theme) = result else {
                            drop(window.prompt(
                                gpui::PromptLevel::Warning,
                                crate::i18n::t("Couldn’t read colors from this image"),
                                Some(crate::i18n::t(
                                    "Try a different image. Your theme is unchanged.",
                                )),
                                &[crate::i18n::t("OK")],
                                cx,
                            ));
                            return;
                        };
                        if let Some(previous) = &profile.theme
                            && previous.dark.is_some()
                        {
                            theme.mode = previous.mode;
                        }
                        change(theme, true, window, cx);
                    },
                );
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_theme::profile_theme::LookSource;

    #[gpui::test]
    fn importing_image_colors_changes_the_profile_only_when_a_file_is_chosen(
        cx: &mut gpui::TestAppContext,
    ) {
        let browser = crate::tests::support::Browser::open(cx);
        let id = browser.profile();
        let theme = || browser.state().profile(id.as_str()).unwrap().theme.clone();
        browser.keys(cx, "cmd-t");
        browser.redraw(cx);
        browser.click(cx, "ntp-customize");
        let pad = browser.drawn(cx, "theme-pad").center();
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_down(pad, gpui::MouseButton::Right, gpui::Modifiers::none());
        visual.simulate_mouse_up(pad, gpui::MouseButton::Right, gpui::Modifiers::none());
        visual.run_until_parked();
        browser.click(cx, "theme-from-image");
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert!(theme().is_none());
        browser.click(cx, "theme-from-image");
        let pictures = tempfile::tempdir().unwrap();
        let fixture = crate::wallpaper::sample_photo(pictures.path());
        cx.simulate_path_prompt_response(|_| Some(vec![fixture]));
        cx.run_until_parked();
        assert!(theme().is_some());
    }

    #[test]
    fn an_image_palette_survives_the_profile_round_trip_as_editable_stops() {
        let theme = image_theme([0x070b11, 0x0b2f4f], true);
        assert_eq!(theme.mode, ThemeMode::Dark);
        assert_eq!(
            theme.look.palette(),
            [RgbaColor::hex(0x070b11), RgbaColor::hex(0x0b2f4f)]
        );
        assert_eq!(ProfileTheme::sanitize(&theme.to_value()), Some(theme));
        let grey = image_theme([0x888888; 2], false);
        assert_eq!(grey.mode, ThemeMode::Light);
        assert_eq!(grey.look.stops.len(), 1);
        let color = grey.look.stops[0].color;
        assert_eq!((color.r, color.g), (color.g, color.b));
    }

    #[test]
    fn mixed_brightness_stays_readable_at_both_ends_of_the_gradient() {
        for (dark, ink, floor) in [(true, RgbaColor::WHITE, 10.), (false, RgbaColor::BLACK, 7.)] {
            for colors in [[0, 0xffffff], [0xffff00, 0x020404], [0x101010, 0x009970]] {
                let theme = image_theme(colors, dark);
                assert_eq!(theme.shown(!dark, LookSource::Own).dark, dark);
                for color in theme.look.palette() {
                    assert!(color.contrast_ratio(ink) >= floor);
                }
            }
        }
    }
}
