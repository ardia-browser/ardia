use ardia_state::{Action, TabId, WindowId};

use crate::AppCoordinator;

impl AppCoordinator {
    fn refuses_to_share(&self, tab: &TabId) -> bool {
        let asked = self.display_request_for(tab).is_some();
        if asked {
            self.answer_display_request(tab, None, None, false);
        }
        asked
    }

    pub(super) fn close_peek_on_escape(&self, window: WindowId, peek: &TabId, has_gpui: bool) {
        if self.refuses_to_share(peek) {
            return;
        }
        if has_gpui {
            let _ = self.for_ui(Some(window), "closePeek", None);
        } else {
            let _ = self.dispatch_action(Action::ClosePeek { window });
        }
    }

    pub(super) fn close_little_ardia_on_escape(&self, window: WindowId) {
        let state = self.store().snapshot();
        let active = state.active_tab(window.as_str());
        if active.is_some_and(|tab| self.refuses_to_share(&tab.id)) {
            return;
        }
        ardia_telemetry::counts::count("little_ardia_escape_closes");
        ardia_ui::host::UiHost::request_window_close(self, window);
    }
}
