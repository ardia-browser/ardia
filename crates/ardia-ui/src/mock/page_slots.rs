use ardia_engine::{PageHole, Rect};
use ardia_state::TabId;

use super::MockUiHost;

impl MockUiHost {
    pub fn measured_page_area(&self) -> Option<(Rect, f32)> {
        self.recorded.lock().page_area
    }

    pub fn measured_page_slots(&self) -> Vec<(TabId, Rect)> {
        self.recorded.lock().page_slots.clone()
    }

    pub fn measured_page_holes_for(&self, tab: &TabId) -> Vec<PageHole> {
        self.recorded
            .lock()
            .page_holes
            .iter()
            .filter(|(cut, _)| cut == tab)
            .map(|(_, hole)| *hole)
            .collect()
    }
}
