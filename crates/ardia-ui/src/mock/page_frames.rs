use ardia_engine::PageFrame;
use ardia_state::TabId;

use super::{MockUiHost, Recorded};

impl Recorded {
    pub(super) fn probe_frame(&mut self, tab: &TabId) -> Option<PageFrame> {
        #[cfg(test)]
        {
            self.frame_probes += 1;
        }
        self.page_frames.get(tab).copied()
    }
}

impl MockUiHost {
    #[cfg(test)]
    pub(crate) fn take_frame_probes(&self) -> usize {
        std::mem::take(&mut self.recorded.lock().frame_probes)
    }

    pub fn set_page_frame(&self, tab: TabId, frame: Option<PageFrame>) {
        let mut recorded = self.recorded.lock();
        match frame {
            Some(frame) => recorded.page_frames.insert(tab, frame),
            None => recorded.page_frames.remove(&tab),
        };
    }
}
