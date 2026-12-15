use ardia_engine::{EngineTabId, TabInfo};
use ardia_state::WindowId;
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::windows::WindowKind;

use crate::coordinator::{AppCoordinator, Owner, StrayTab};

impl AppCoordinator {
    pub(super) fn shelter_private_tab(
        &self,
        source: WindowId,
        tab: EngineTabId,
        known: &Owner,
        info: &TabInfo,
    ) {
        let Some((window, Some(placeholder))) =
            self.open_window_for(WindowKind::Incognito, Some(known), info.profile)
        else {
            log::warn!("{tab} is private but has no private window, so it closes");
            self.bridge.lock().closing_tabs.insert(tab);
            if let Some(engine) = self.engine() {
                let _ = engine.close_now(tab);
            }
            return;
        };
        log::info!("{tab} is private, so it moves to its own private window");
        let initial_url =
            (!ardia_state::tabs::is_blank_address(&info.url)).then(|| info.url.clone());
        self.bridge.lock().strays.insert(
            window,
            StrayTab {
                source,
                page: tab,
                placeholder: placeholder.clone(),
                rewrite: None,
                captured_url: initial_url.clone(),
            },
        );
        if let Some(url) = initial_url {
            self.dispatch_quietly(Action::UpdatePage {
                tab: placeholder,
                update: PageUpdate {
                    url: Some(url),
                    title: (!info.title.is_empty()).then(|| info.title.clone()),
                    ..PageUpdate::default()
                },
            });
        }
        self.mark_dirty();
    }

    pub(super) fn capture_stray_from_event(&self, tab: EngineTabId, url: Option<&str>) {
        let stray = self
            .bridge
            .lock()
            .strays
            .iter()
            .find(|(_, stray)| stray.page == tab)
            .map(|(window, stray)| (window.clone(), stray.clone()));
        if let Some((window, stray)) = stray {
            let info = self.engine().and_then(|engine| engine.tab_info(tab).ok());
            let resolved = url.or_else(|| info.as_ref().map(|info| info.url.as_str()));
            if let Some(resolved) = resolved {
                let title = info.as_ref().map(|info| info.title.as_str());
                self.capture_private_stray_url(
                    &self.store.snapshot(),
                    &window,
                    &stray,
                    resolved,
                    title,
                );
            }
        }
    }
}
