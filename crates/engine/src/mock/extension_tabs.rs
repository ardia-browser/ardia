use super::MockBrowserEngine;
use crate::error::EngineResult;
use crate::events::EngineEvent;
use crate::types::{EngineProfileId, EngineTabId, EngineWindowId, ExtensionViewKind, TabOffer};

impl MockBrowserEngine {
    pub fn set_extension_popup(&self, extension_id: &str, url: Option<&str>) {
        let mut state = self.state.lock();
        match url {
            Some(url) => state
                .extension_popups
                .insert(extension_id.to_owned(), url.to_owned()),
            None => state.extension_popups.remove(extension_id),
        };
    }

    pub fn set_side_panel_on_action_click(&self, extension_id: &str, opens: bool) {
        let mut state = self.state.lock();
        if opens {
            state
                .side_panels_on_action_click
                .insert(extension_id.to_owned());
        } else {
            state.side_panels_on_action_click.remove(extension_id);
        }
    }

    pub fn set_presents_extension_windows(&self, presents: bool) {
        self.presents_extension_windows
            .store(presents, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn set_extension_views_unsupported(&self, unsupported: bool) {
        self.state.lock().no_extension_views = unsupported;
    }

    pub fn set_ended_popup(&self, popup: ExtensionViewKind) {
        self.state.lock().ended_popup = Some(popup);
    }

    pub fn offer_tab(&self, offer: TabOffer, profile: EngineProfileId) {
        self.state
            .lock()
            .offers
            .insert(offer.id.clone(), (offer.clone(), profile));
        self.bus.publish(EngineEvent::TabOffered { offer });
    }

    pub fn simulate_extension_tab(
        &self,
        window: EngineWindowId,
        profile: EngineProfileId,
        url: &str,
    ) -> EngineResult<EngineTabId> {
        let mut events = Vec::new();
        let tab = {
            let mut state = self.state.lock();
            state.window(window)?;
            state.add_tab(window, url, profile, false, &mut events)
        };
        self.publish_all(events);
        Ok(tab)
    }
}
