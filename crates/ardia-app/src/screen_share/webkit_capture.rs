use crate::coordinator::AppCoordinator;
use ardia_state::TabId;
use ardia_ui::host_data::HostTopics;

impl AppCoordinator {
    pub(crate) fn webkit_capture_dropped(&self, tab: &TabId, request_ids: Vec<String>) {
        let (asked, idle) = {
            let mut bridge = self.bridge.lock();
            (
                bridge.share.requests.contains_key(tab),
                bridge.share.drop_request(tab),
            )
        };
        if idle {
            crate::screen_capture::clear_thumbs();
        }
        if asked {
            self.signal.emit(HostTopics::PAGE);
        }
        let mut changed = false;
        for id in request_ids {
            changed |= self.bridge.lock().prompts.settle_request(&id).is_some();
        }
        if changed {
            self.publish_prompts(tab);
        }
    }
}
