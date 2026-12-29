use crate::window::WindowRegistry;
use gpui::Context;
use state::{BrowserState, ProfileId, WindowId};

use super::SettingsWindowView;
use crate::host::UtilityWindowKind;

pub(super) fn matching_main(state: &BrowserState, profile: Option<&ProfileId>) -> Option<WindowId> {
    let main = state.main_window_for(profile)?;
    profile
        .is_none_or(|p| state.windows[main].profile_id == *p)
        .then(|| main.clone())
}

impl SettingsWindowView {
    pub(super) fn clear_data_target(&self, state: &BrowserState) -> Option<ProfileId> {
        if self.pane != super::Pane::Profiles {
            return super::panes::selected_profile(self);
        }
        if !state.settings.spaces_enabled {
            return None;
        }
        let owner = self.selected_identity()?;
        state::profile_circles::representative(state, &owner)
    }

    pub(super) fn pass_on(&self, id: &str, cx: &mut Context<Self>) {
        if id != "clearBrowsingData" || !self.state.settings.spaces_enabled {
            crate::window::app_shortcuts::pass_on(&self.host, UtilityWindowKind::Settings, id, cx);
            return;
        }
        let state = self.host.store().snapshot();
        let Some(profile) = self.clear_data_target(&state) else {
            return;
        };
        let main = matching_main(&state, Some(&profile));
        if let Some(handle) = main.and_then(|main| WindowRegistry::get(&main, cx)) {
            let _ = handle.update(cx, |view, window, cx| {
                view.run_command(id, window, cx);
                window.activate_window();
            });
        } else {
            let url = crate::pages::PageKind::History.page().url();
            self.open_url(url.clone(), Some(profile.clone()), cx);
            let state = self.host.store().snapshot();
            if let Some(window) = matching_main(&state, Some(&profile))
                && let Some(tab) = state.active_tab(window.as_str())
                && tab.profile_id == profile
                && tab.url == url
            {
                crate::pages::history::request_clear_data(&window);
            }
        }
    }
}
