use ardia_state::TabId;

use super::{HostCall, MockUiHost};
use crate::host_data::{HostTopics, MediaCapture};
use crate::media::call::CallControl;
use crate::media::session::NowPlaying;

impl MockUiHost {
    pub fn set_media_access(&self, tab: &TabId, access: MediaCapture) {
        self.recorded
            .lock()
            .media_access
            .insert(tab.clone(), access);
        {
            let mut media = self.media.lock();
            media.note_call_capture(tab, access);
            if access.calling() {
                media.calls.note_frame(tab, "top");
            }
        }
        self.signal.emit(HostTopics::PAGE);
    }

    pub fn set_media_pip_open(&self, tab: &TabId, open: bool) {
        if open {
            self.recorded.lock().media_pips.insert(tab.clone());
        } else {
            self.recorded.lock().media_pips.remove(tab);
        }
        self.signal.emit(HostTopics::PAGE);
    }

    pub fn set_now_playing(&self, tab: &TabId, report: Option<NowPlaying>, now_ms: f64) {
        let state = self.store.snapshot();
        self.media.lock().apply_call(&state, tab, report, now_ms);
        self.signal.emit(HostTopics::PAGE);
    }

    pub(super) fn call_control(&self, tab: TabId, control: CallControl) {
        self.media.lock().calls.toggle(&tab, control);
        self.record(HostCall::Call(tab, control));
    }
}
