use super::{MockBrowserEngine, MockCall, origin_of, title_for};
use crate::BrowserEngine;
use crate::error::EngineResult;
use crate::events::EngineEvent;
use crate::types::{EngineProfileId, EngineTabId, EngineWindowId, NavigationEntry, OpenTab};

impl crate::LaunchTabs for MockBrowserEngine {
    fn prepare_launch_tab(&self, request: &OpenTab, history: Option<&str>) -> EngineResult<bool> {
        let mut state = self.state.lock();
        state.profile(request.profile)?;
        let history = history.map(str::to_owned);
        state
            .calls
            .push(MockCall::PrepareLaunchTab(request.clone(), history.clone()));
        state.launch_tab = Some((request.clone(), history));
        Ok(true)
    }

    fn discard_launch_tab(&self, _profile: EngineProfileId) -> EngineResult<()> {
        let mut state = self.state.lock();
        state.calls.push(MockCall::DiscardLaunchTab);
        state.launch_tab = None;
        Ok(())
    }

    fn adopt_launch_tab(
        &self,
        window: EngineWindowId,
        request: &OpenTab,
    ) -> EngineResult<Option<EngineTabId>> {
        let Some((prepared, history)) = self.state.lock().launch_tab.take() else {
            return Ok(None);
        };
        if &prepared != request {
            return Ok(None);
        }
        self.state
            .lock()
            .calls
            .push(MockCall::AdoptLaunchTab(window));
        if let Some(history) = history {
            self.restore_tab(
                window,
                Some(&history),
                request.profile,
                false,
                request.container.as_deref(),
            )
        } else {
            self.open_tab(window, prepared).map(Some)
        }
    }
}

impl MockBrowserEngine {
    pub fn set_pending_page(&self, tab: EngineTabId, url: &str, loading: bool) -> EngineResult<()> {
        let mut state = self.state.lock();
        let entry = state.tab(tab)?;
        entry.history.clear();
        entry.index = 0;
        entry.info.url = url.to_owned();
        entry.info.loading = loading;
        entry.info.committed_url.clear();
        entry.info.committed_document_count = 0;
        Ok(())
    }

    pub fn push_same_document(&self, tab: EngineTabId, url: &str) -> EngineResult<()> {
        let (can_go_back, can_go_forward) = {
            let mut state = self.state.lock();
            let entry = state.tab(tab)?;
            let keep = if entry.history.is_empty() {
                0
            } else {
                entry.index + 1
            };
            entry.history.truncate(keep);
            for item in &mut entry.history {
                item.current = false;
            }
            entry.history.push(NavigationEntry {
                url: url.to_owned(),
                title: title_for(url),
                committed: true,
                current: true,
            });
            entry.index = entry.history.len() - 1;
            entry.info.url = url.to_owned();
            entry.info.committed_url = url.to_owned();
            let origin = origin_of(url);
            entry.info.committed_origin = origin.clone();
            entry.info.document_origin = origin;
            entry.info.can_go_back = entry.index > 0;
            entry.info.can_go_forward = entry.index + 1 < entry.history.len();
            (entry.info.can_go_back, entry.info.can_go_forward)
        };
        self.bus.publish(EngineEvent::UrlChanged {
            tab,
            url: url.to_owned(),
        });
        self.bus.publish(EngineEvent::NavigationStateChanged {
            tab,
            can_go_back,
            can_go_forward,
        });
        Ok(())
    }
}
