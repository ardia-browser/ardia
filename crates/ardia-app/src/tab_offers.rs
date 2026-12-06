use ardia_engine::{EngineBackend, EngineWindowId, TabOffer};
use ardia_state::WindowId;
use ardia_state::windows::WindowKind;

use crate::coordinator::{AppCoordinator, ShellEffect};

const CHROMIUM_NEW_TAB_HOSTS: [&str; 3] = ["newtab", "new-tab-page", "new-tab-page-third-party"];

pub fn is_chromium_new_tab_page(url: &str) -> bool {
    if ardia_state::tabs::is_new_tab_address(url) {
        return true;
    }
    let url = url.trim();
    let scheme = "chrome://";
    let Some(rest) = url
        .get(..scheme.len())
        .filter(|given| given.eq_ignore_ascii_case(scheme))
        .and_then(|_| url.get(scheme.len()..))
    else {
        return false;
    };
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    CHROMIUM_NEW_TAB_HOSTS
        .iter()
        .any(|known| host.eq_ignore_ascii_case(known))
}

impl AppCoordinator {
    pub(crate) fn take_tab_offer(&self, offer: TabOffer) {
        if self.backend() != EngineBackend::Linux {
            log::info!(
                "the engine offered a tab for {} that this host doesn't adopt",
                offer.url
            );
            return;
        }
        let Some(engine) = self.engine() else {
            return;
        };
        let refuse = |why: &str| {
            if let Err(problem) = engine.refuse_offer(&offer.id) {
                log::debug!("an offered tab ({why}) couldn't be refused: {problem}");
            }
        };
        if is_chromium_new_tab_page(&offer.url) {
            refuse("Chromium's New Tab page");
            if !offer.foreground {
                log::info!("Chromium opened its New Tab page behind, so nothing opens");
                return;
            }
            let Some(window) = self.window_for_new_tab_offer(&offer) else {
                log::info!("Chromium opened its New Tab page while no browser window is open");
                return;
            };
            ardia_telemetry::counts::count("linux_chromium_new_tabs_rerouted");
            self.effect(ShellEffect::RunCommand {
                window,
                window_number: None,
                command: "newTab".to_owned(),
                mouse_flags: None,
            });
            return;
        }
        let Some((engine_window, window)) = self.window_for_offer(&offer) else {
            log::info!("the engine offered a tab while no Ardia window takes tabs");
            refuse("no window");
            return;
        };
        match engine.adopt_offer(engine_window, &offer.id) {
            Ok(tab) => {
                ardia_telemetry::counts::count("linux_engine_tabs_adopted");
                log::info!("{tab}, which Chromium opened on its own, joined {window}");
            }
            Err(problem) => {
                log::warn!("a tab Chromium opened couldn't join {window}: {problem}");
                refuse("adoption failed");
            }
        }
    }

    pub(crate) fn window_for_new_tab_offer(&self, offer: &TabOffer) -> Option<WindowId> {
        let browser = |engine_window: EngineWindowId| {
            self.attached_window_of_kind(engine_window, |kind| {
                matches!(kind, WindowKind::Main | WindowKind::Incognito)
            })
        };
        offer
            .window
            .and_then(browser)
            .or_else(|| self.window_for_new_tabs(offer.profile_id).and_then(browser))
            .or_else(|| self.window_for_new_tabs(None).and_then(browser))
            .map(|(_, window)| window)
    }

    pub(crate) fn window_for_offer(&self, offer: &TabOffer) -> Option<(EngineWindowId, WindowId)> {
        let takes_tabs = |engine_window: EngineWindowId| {
            self.attached_window_of_kind(engine_window, WindowKind::has_tabs)
        };
        offer
            .window
            .and_then(takes_tabs)
            .or_else(|| {
                self.window_for_new_tabs(offer.profile_id)
                    .and_then(takes_tabs)
            })
            .or_else(|| self.front_window_taking_tabs())
    }

    fn attached_window_of_kind(
        &self,
        engine_window: EngineWindowId,
        wanted: impl Fn(WindowKind) -> bool,
    ) -> Option<(EngineWindowId, WindowId)> {
        let window = self.state_window(engine_window)?;
        self.store()
            .snapshot()
            .window(window.as_str())
            .is_some_and(|shown| wanted(shown.kind))
            .then_some((engine_window, window))
    }

    fn front_window_taking_tabs(&self) -> Option<(EngineWindowId, WindowId)> {
        let state = self.store().snapshot();
        let bridge = self.bridge.lock();
        state
            .focus_order
            .iter()
            .chain(state.window_order.iter())
            .filter(|id| {
                state
                    .window(id.as_str())
                    .is_some_and(|shown| shown.kind.has_tabs())
            })
            .find_map(|id| {
                bridge
                    .windows
                    .by_left(id)
                    .map(|engine| (*engine, id.clone()))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_chromiums_new_tab_page_counts() {
        for url in [
            "chrome://newtab/",
            "chrome://new-tab-page/",
            "CHROME://New-Tab-Page",
            "chrome://new-tab-page-third-party/?x=1",
            "chrome://newtab/#most-visited",
        ] {
            assert!(is_chromium_new_tab_page(url), "{url}");
        }
        for url in [
            "https://new-tab-page.example/",
            "chrome://new-tab-pages/",
            "chrome://history/",
            "about:blank",
            "",
        ] {
            assert!(!is_chromium_new_tab_page(url), "{url}");
        }
    }
}
