use engine::{LinkActivation, TabOffer};
use state::actions::{Action, NewTab};
use state::windows::WindowKind;
use state::{BrowserState, ProfileId, WindowId};

use crate::coordinator::AppCoordinator;

const REGULAR_ONLY_HOSTS: [&str; 4] = ["settings", "help", "extensions", "password-manager"];

fn is_regular_only(url: &str) -> bool {
    state::omnibox::url::app_url_origin(url)
        .as_deref()
        .and_then(|origin| origin.rsplit_once("://"))
        .is_some_and(|(_, host)| REGULAR_ONLY_HOSTS.contains(&host))
}

fn asked_from_incognito(state: &BrowserState, action: &Action) -> Option<(ProfileId, String)> {
    let (profile, input) = match action {
        Action::Navigate { tab, input } => (state.tab(tab.as_str())?.profile_id.clone(), input),
        Action::NewTab { window, tab } => (
            state.window(window.as_str())?.profile_id.clone(),
            tab.url.as_ref()?,
        ),
        Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile,
            url: Some(url),
            ..
        } => {
            let profile = profile
                .clone()
                .unwrap_or_else(|| state.last_active_profile());
            return is_regular_only(url).then(|| (original(&profile), url.clone()));
        }
        _ => return None,
    };
    if !profile.is_incognito() {
        return None;
    }
    let search = &state.default_search_engine(&profile).url;
    let url = state::omnibox::url::resolve_input(input, search);
    is_regular_only(&url).then(|| (original(&profile), url))
}

fn original(profile: &ProfileId) -> ProfileId {
    if profile.is_incognito() {
        profile.incognito_original()
    } else {
        profile.clone()
    }
}

impl AppCoordinator {
    pub(crate) fn out_of_incognito(&self, action: Action) -> Action {
        let asked = asked_from_incognito(&self.store().snapshot(), &action);
        let Some((profile, url)) = asked else {
            return action;
        };
        let shown = || {
            let state = self.shown_state();
            state.main_window_for(Some(&profile)).cloned()
        };
        let window = shown().or_else(|| {
            self.show_held_window_in(Some(&profile));
            shown()
        });
        let Some(window) = window else {
            return Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(profile),
                url: Some(url),
                frame: None,
            };
        };
        self.focus_existing_link_window(window.clone(), LinkActivation::Normal);
        Action::NewTab {
            window,
            tab: NewTab {
                url: Some(url),
                profile: Some(profile),
                ..NewTab::default()
            },
        }
    }

    pub(crate) fn show_page_kept_out_of_incognito(&self, offer: &TabOffer, window: &WindowId) {
        if !offer.foreground || !offer.user_gesture || !is_regular_only(&offer.url) {
            return;
        }
        let state = self.shown_state();
        let kind = |window: &WindowId| state.window(window.as_str()).map(|w| w.kind);
        let front = self.focused_window();
        if kind(window) == Some(WindowKind::Main)
            && front.as_ref().and_then(kind) == Some(WindowKind::Incognito)
        {
            self.focus_existing_link_window(window.clone(), LinkActivation::Normal);
        }
    }
}
