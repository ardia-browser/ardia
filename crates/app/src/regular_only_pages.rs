use engine::{LinkActivation, TabOffer};
use state::actions::{Action, NewTab, Outcome};
use state::omnibox::url::is_regular_only_page;
use state::windows::WindowKind;
use state::{BrowserState, ProfileId, TabId, WindowId};

use crate::coordinator::AppCoordinator;

struct Asked {
    profile: ProfileId,
    url: String,
    background: bool,
}

fn asked_from_incognito(state: &BrowserState, action: &Action) -> Option<Asked> {
    let shown = |window: &WindowId| Some(state.window(window.as_str())?.profile_id.clone());
    let mut background = false;
    let (profile, input) = match action {
        Action::Navigate { tab, input } => (state.tab(tab.as_str())?.profile_id.clone(), input),
        Action::NewTab { window, tab } => {
            background = tab.background;
            let saved = tab.snapshot.as_ref().map(|s| &s.url);
            (shown(window)?, tab.url.as_ref().or(saved)?)
        }
        Action::OpenSplitPane {
            window,
            url: Some(url),
            ..
        } => (shown(window)?, url),
        Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile,
            url: Some(url),
            ..
        } => {
            let profile = profile.clone();
            let profile = profile.unwrap_or_else(|| state.last_active_profile());
            return is_regular_only_page(url).then(|| Asked {
                profile: original(&profile),
                url: url.trim().to_owned(),
                background,
            });
        }
        _ => return None,
    };
    if !profile.is_incognito() {
        return None;
    }
    let search = &state.default_search_engine(&profile).url;
    let url = state::omnibox::url::resolve_input(input, search);
    is_regular_only_page(&url).then(|| Asked {
        profile: original(&profile),
        url,
        background,
    })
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
        let Some(Asked {
            profile,
            url,
            background,
        }) = asked
        else {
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
        if !background {
            self.focus_existing_link_window(window.clone(), LinkActivation::Normal);
        }
        Action::NewTab {
            window,
            tab: NewTab {
                url: Some(url),
                profile: Some(profile),
                background,
                ..NewTab::default()
            },
        }
    }

    pub(crate) fn window_opened_by(&self, outcome: &Outcome) -> Option<WindowId> {
        let holder = |tab: &TabId| {
            let state = self.store().snapshot();
            state.tab(tab.as_str()).map(|t| t.window_id.clone())
        };
        let window = outcome.window.clone();
        window.or_else(|| outcome.tab.as_ref().and_then(holder))
    }

    pub(crate) fn show_page_kept_out_of_incognito(&self, offer: &TabOffer, window: &WindowId) {
        if !offer.foreground || !offer.user_gesture || !is_regular_only_page(&offer.url) {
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
