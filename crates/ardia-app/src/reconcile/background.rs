use std::sync::Arc;

use ardia_engine::{BrowserEngine, EngineTabId, Rgba, TabCommand};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, ProfileId, WindowId};

use crate::coordinator::AppCoordinator;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BackgroundKey {
    profile: ProfileId,
    color: ardia_theme::ProfileColor,
    custom: Option<Arc<ardia_theme::ProfileTheme>>,
    appearance: ardia_state::settings::Appearance,
    flags: u8,
    palette_revision: u64,
}

impl AppCoordinator {
    pub(crate) fn cached_contents_background(
        &self,
        state: &BrowserState,
        window: &WindowId,
        system_dark: bool,
    ) -> Rgba {
        let Some(listed) = state.window(window.as_str()) else {
            return contents_background(state, window, system_dark);
        };
        let profile = if listed.profile_id.is_incognito() {
            listed.profile_id.incognito_original()
        } else {
            listed.profile_id.clone()
        };
        let look = state.profile(profile.as_str());
        let flags = u8::from(listed.kind == WindowKind::Incognito)
            | (u8::from(state.settings.spaces_follow_appearance) << 1)
            | (u8::from(state.settings.adapt_text_to_color) << 2)
            | (u8::from(state.settings.high_contrast_text(false)) << 3)
            | (u8::from(system_dark) << 4);
        let key = BackgroundKey {
            profile,
            color: look.map_or(ardia_theme::ProfileColor::Plum, |p| p.color.preset()),
            custom: look.and_then(|p| p.theme.clone()),
            appearance: state.settings.appearance,
            flags,
            palette_revision: ardia_theme::theme_file::revision(),
        };
        if let Some((previous, color)) = self.bridge.lock().contents_backgrounds.get(window)
            && *previous == key
        {
            return *color;
        }
        let color = contents_background(state, window, system_dark);
        self.bridge
            .lock()
            .contents_backgrounds
            .insert(window.clone(), (key, color));
        color
    }
}

pub(crate) fn contents_background(
    state: &BrowserState,
    window: &WindowId,
    system_dark: bool,
) -> Rgba {
    let treatment = state.theme(window.as_str(), system_dark, false).treatment();
    let base = if treatment.dark {
        ardia_theme::RgbaColor::rgb8(36, 36, 36)
    } else {
        ardia_theme::RgbaColor::WHITE
    };
    let color = treatment
        .content_fill
        .over(treatment.composite(0.5, 0.5, base));
    Rgba {
        r: f64::from(color.r),
        g: f64::from(color.g),
        b: f64::from(color.b),
        a: 1.0,
    }
}

pub(super) fn apply_contents_background(
    engine: &dyn BrowserEngine,
    tab: EngineTabId,
    color: Rgba,
) -> bool {
    engine
        .tab_command(
            tab,
            TabCommand::SetContentsBackgroundColor { color: Some(color) },
        )
        .is_ok()
}
