use ardia_engine::LinkActivation;
use ardia_state::actions::Action;
use ardia_state::platform::PlatformProfile;
use ardia_state::settings::Settings;
use ardia_state::{ProfileId, TabId, WindowId};

use crate::coordinator::{AppCoordinator, ShellEffect};
use crate::links::{LinkOrigin, LinkPlan};
use crate::notifications::{NotificationResponse, RichNotification};

pub const NOTICE_ID: &str = "links:background";

pub(crate) fn quietened(settings: &Settings, plan: &LinkPlan, origin: LinkOrigin) -> LinkOrigin {
    let quiet = settings.open_links_in_background
        && PlatformProfile::current().capabilities.background_links()
        && !origin.at_launch
        && origin.activation != LinkActivation::Background
        && matches!(plan, LinkPlan::NewTab { .. });
    if !quiet {
        return origin;
    }
    LinkOrigin {
        activation: LinkActivation::Background,
        notice: true,
        ..origin
    }
}

fn notice_body(url: &str, profile: &ProfileId) -> String {
    if profile.is_incognito() {
        return "Click to go to the tab.".to_owned();
    }
    format!("{}. Click to go to the tab.", crate::handoff::site_of(url))
}

impl AppCoordinator {
    pub(crate) fn notice_background_link(&self, tab: &TabId) {
        let state = self.store().snapshot();
        let Some(opened) = state.tab(tab.as_str()) else {
            return;
        };
        ardia_telemetry::counts::count("external_links_opened_behind");
        self.web_notifier().post_rich(&RichNotification {
            id: NOTICE_ID.to_owned(),
            title: "Link opened in the background".to_owned(),
            body: notice_body(&opened.url, &opened.profile_id),
            silent: true,
            info: vec![("tabId".to_owned(), tab.to_string())],
            ..RichNotification::default()
        });
    }

    fn background_link(&self, response: &NotificationResponse) -> Option<(TabId, WindowId)> {
        let (_, tab) = response.info.iter().find(|(key, _)| key == "tabId")?;
        let state = self.store().snapshot();
        let tab = state.tab(tab)?;
        Some((tab.id.clone(), tab.window_id.clone()))
    }

    pub(crate) fn open_background_link(
        &self,
        response: &NotificationResponse,
        activate: impl FnOnce(&str),
    ) {
        if response.action != "click" {
            return;
        }
        let Some((tab, window)) = self.background_link(response) else {
            return;
        };
        ardia_telemetry::counts::count("external_links_behind_clicks");
        self.dispatch_quietly(Action::ActivateTab { tab });
        activate(&response.action);
        self.effect(ShellEffect::ActivateNotification {
            window,
            token: response.activation_token.clone(),
        });
        self.mark_dirty();
    }
}

#[cfg(test)]
#[path = "background_links_tests.rs"]
mod tests;
