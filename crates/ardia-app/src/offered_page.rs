use std::collections::HashMap;

use ardia_engine::{EngineError, EngineWindowId};
use ardia_state::windows::BrowserWindow;
use ardia_state::{BrowserState, WindowId};

use crate::coordinator::AppCoordinator;

pub(crate) type OfferedPages = HashMap<WindowId, (EngineWindowId, Option<(String, String)>)>;

fn on_the_web(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

fn page_to_offer(state: &BrowserState, window: &BrowserWindow) -> Option<(String, String)> {
    let tab = state.active_tab(window.id.as_str())?;
    let private = window.profile_id.is_incognito() || tab.profile_id.is_incognito();
    (!private && on_the_web(&tab.url)).then(|| {
        (
            tab.url.clone(),
            crate::scripting::tab_title(state, tab.id.as_str()),
        )
    })
}

impl AppCoordinator {
    pub(crate) fn offer_pages_to_other_devices(&self) {
        let Some(engine) = self.engine() else {
            return;
        };
        let state = self.shown_state();
        self.bridge
            .lock()
            .offered_pages
            .retain(|id, _| state.window(id.as_str()).is_some());
        for window in state
            .window_order
            .iter()
            .filter_map(|id| state.window(id.as_str()))
        {
            let Some(engine_window) = self.engine_window(&window.id) else {
                continue;
            };
            let offer = (engine_window, page_to_offer(&state, window));
            if self.bridge.lock().offered_pages.get(&window.id) == Some(&offer) {
                continue;
            }
            let page = offer
                .1
                .as_ref()
                .map(|(url, title)| (url.as_str(), title.as_str()));
            match engine.offer_page(engine_window, page) {
                Ok(()) | Err(EngineError::Unsupported(_)) => {
                    self.bridge
                        .lock()
                        .offered_pages
                        .insert(window.id.clone(), offer);
                }
                Err(problem) => log::debug!("{} couldn't offer its page: {problem}", window.id),
            }
        }
    }
}
