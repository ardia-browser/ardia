use std::sync::Arc;

use ardia_state::TabId;

use super::MockUiHost;
use crate::host_data::HostTopics;

impl MockUiHost {
    pub fn set_tab_picture(&self, tab: &TabId, picture: Arc<gpui::RenderImage>) {
        {
            let mut recorded = self.recorded.lock();
            let replaced = recorded.tab_pictures.insert(tab.clone(), picture);
            recorded.retired_tab_pictures.extend(replaced);
        }
        self.signal.emit(HostTopics::PICTURES);
    }

    pub fn wanted_pictures(&self) -> Vec<TabId> {
        self.recorded.lock().wanted_pictures.clone()
    }

    pub fn wanted_saved_pictures(&self) -> Vec<TabId> {
        self.recorded.lock().wanted_saved_pictures.clone()
    }

    pub fn remembered_pictures(&self) -> Vec<TabId> {
        self.recorded.lock().remembered_pictures.clone()
    }
}
