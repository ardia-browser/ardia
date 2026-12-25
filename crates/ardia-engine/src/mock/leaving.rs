use super::{LeaveAsker, MockBrowserEngine, MockState};
use crate::BrowserEngine as _;
use crate::commands::WindowCommand;
use crate::events::EngineEvent;
use crate::types::EngineTabId;

impl MockState {
    pub(super) fn asks_for_tab(&self, tab: EngineTabId) -> bool {
        matches!(self.leave_prompts.get(&tab), Some(LeaveAsker::Tab(_)))
    }
}

impl MockBrowserEngine {
    pub fn leave_prompts(&self) -> Vec<EngineTabId> {
        self.state.lock().leave_prompts.keys().copied().collect()
    }

    pub fn answer_leave_prompt(&self, tab: EngineTabId, leave: bool) -> bool {
        let asker = self.state.lock().leave_prompts.remove(&tab);
        match asker {
            None => false,
            Some(LeaveAsker::Tab(responder)) => {
                responder.send(Ok(leave));
                true
            }
            Some(LeaveAsker::Window(window)) if leave => {
                if let Ok(entry) = self.state.lock().tab(tab) {
                    entry.info.asks_before_leaving = false;
                }
                let _ = self.window_command(window, WindowCommand::Close);
                true
            }
            Some(LeaveAsker::Window(window)) => {
                self.bus
                    .publish(EngineEvent::WindowCloseCancelled { window });
                true
            }
        }
    }
}
