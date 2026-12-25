use super::{MockBrowserEngine, MockState};
use crate::error::EngineResult;
use crate::types::{EngineBackend, EngineTabId};

impl MockBrowserEngine {
    pub fn set_asks_before_leaving(&self, tab: EngineTabId, asks: bool) -> EngineResult<()> {
        self.state.lock().tab(tab)?.info.asks_before_leaving = asks;
        Ok(())
    }
}

impl MockState {
    pub(super) fn asks_as_its_window_closes(
        &self,
        backend: EngineBackend,
        tabs: &[EngineTabId],
    ) -> Option<EngineTabId> {
        if matches!(backend, EngineBackend::Linux | EngineBackend::Windows) {
            return None;
        }
        let asks = |tab: &EngineTabId| {
            self.tabs
                .get(tab)
                .is_some_and(|entry| entry.info.asks_before_leaving)
        };
        tabs.iter().copied().find(asks)
    }
}
