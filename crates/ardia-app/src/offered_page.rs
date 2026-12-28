use std::collections::HashMap;

use ardia_engine::{EngineError, EngineWindowId};
use ardia_state::windows::BrowserWindow;
use ardia_state::{BrowserState, WindowId};

use crate::coordinator::AppCoordinator;

pub(crate) type OfferedPages = HashMap<WindowId, (EngineWindowId, Option<(String, String)>)>;

fn web_address_without_credentials(url: &str) -> Option<String> {
    let mut address = url::Url::parse(url).ok()?;
    if !matches!(address.scheme(), "http" | "https") {
        return None;
    }
    address.set_username("").ok()?;
    address.set_password(None).ok()?;
    Some(address.into())
}

impl AppCoordinator {
    fn page_to_offer(
        &self,
        state: &BrowserState,
        window: &BrowserWindow,
    ) -> Option<(String, String)> {
        let tab = state.active_tab(window.id.as_str())?;
        if window.profile_id.is_incognito() || tab.profile_id.is_incognito() {
            return None;
        }
        if tab.is_pinned()
            && !self.is_webkit_page(&tab.id)
            && self
                .engine_tab(&tab.id)
                .is_none_or(|page| self.on_initial_blank_document(page))
        {
            return None;
        }
        let address = web_address_without_credentials(&tab.url)?;
        Some((address, crate::scripting::tab_title(state, tab.id.as_str())))
    }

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
            let offer = (engine_window, self.page_to_offer(&state, window));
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
                Err(problem) => {
                    self.bridge.lock().offered_pages.remove(&window.id);
                    log::debug!("{} couldn't offer its page: {problem}", window.id);
                }
            }
        }
    }
}
