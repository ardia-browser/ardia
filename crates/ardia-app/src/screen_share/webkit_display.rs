use crate::coordinator::AppCoordinator;
use ardia_state::TabId;
use ardia_ui::host_data::HostTopics;
use ardia_ui::media::share::DisplayRequest;

impl AppCoordinator {
    pub(crate) fn webkit_display_request(&self, tab: &TabId, origin: String, frame_origin: String) {
        let request = DisplayRequest {
            id: uuid::Uuid::new_v4().to_string(),
            origin,
            frame_origin,
        };
        let stale = self
            .bridge
            .lock()
            .share
            .requests
            .insert(tab.clone(), request);
        if stale.is_some() {
            crate::webkit::permissions::answer_display(tab, None);
        }
        self.signal.emit(HostTopics::PAGE);
    }
}
