use std::sync::Arc;

use state::commands::Command;
use state::{BrowserState, WindowId};

use super::{CommandPanel, PreparedAction};

impl CommandPanel {
    pub(super) fn actions_that_run(
        &self,
        state: &BrowserState,
        window: &WindowId,
    ) -> Vec<Arc<PreparedAction>> {
        let own = Some(window).filter(|id| state.window(id.as_str()).is_some());
        let window = own.or(self.action_window.as_ref()).unwrap_or(window);
        self.actions
            .iter()
            .filter(|p| runs_in(state, window, &p.action().id))
            .cloned()
            .collect()
    }
}

pub fn runs_on(command: Command, url: &str) -> bool {
    use Command::*;
    match command {
        Capture
        | CaptureVisiblePage
        | CaptureFullPage
        | Print
        | PrintWithSystemDialog
        | SavePage => !url.is_empty() && !crate::pages::is_internal(url),
        ViewSource | InstallPageAsApp | OpenInApp | EmailPageLocation | TogglePageEngine => {
            is_web_page(url)
        }
        ToggleReader => is_web_page(url) || starts_with(url, "file:"),
        BoostThisSite | ToggleBoost => state::boosts::canonical_origin(url).is_some(),
        HideElement => crate::site::model::hiding_host(url).is_some(),
        ToggleAdaptiveDarkModeForSite => state::adaptive_dark::site_of(url).is_some(),
        BookmarkPage | Share | CopyUrl | CopyUrlAsMarkdown | ZoomIn | ZoomOut | ZoomReset
        | JumpToSelection => !url.is_empty(),
        _ => true,
    }
}

fn is_web_page(url: &str) -> bool {
    starts_with(url, "http://") || starts_with(url, "https://")
}

fn starts_with(url: &str, scheme: &str) -> bool {
    url.trim_start()
        .get(..scheme.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
}

fn runs_in(state: &BrowserState, window: &WindowId, id: &str) -> bool {
    let Some((command, _)) = Command::parse_id(id) else {
        return true;
    };
    let window = window.as_str();
    if command == Command::ReplacePinnedUrl {
        return state
            .active_tab(window)
            .is_some_and(|tab| state::actions::can_replace_pinned_url(state, tab));
    }
    if matches!(command, Command::BoostThisSite | Command::ToggleBoost) {
        return state
            .active_tab(window)
            .is_some_and(|tab| state::boosts::offered(state, tab));
    }
    let copies_selected_tabs = matches!(command, Command::CopyUrl | Command::CopyUrlAsMarkdown)
        && state.shown_peek(window).is_none()
        && state.window(window).is_some_and(|shown| {
            let selected = shown.chrome.selection.iter();
            let addressed = selected
                .filter_map(|id| state.tab(id.as_str()))
                .filter(|tab| !tab.url.is_empty());
            addressed.take(2).count() == 2
        });
    let page = if command.acts_on_peek() {
        state.shown_page(window)
    } else {
        state.active_tab(window)
    };
    copies_selected_tabs
        || state.window(window).is_none()
        || runs_on(command, page.map_or("", |page| page.url.as_ref()))
}
