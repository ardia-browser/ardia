use std::sync::atomic::Ordering;

use serde_json::{Map, Value};

use super::{Client, Msg, Worker};

impl Client {
    pub(crate) fn save_after_queued_events(&self, patch: Map<String, Value>) {
        {
            let mut saved = self.saved.lock();
            saved.apply_held(patch);
            self.revision.fetch_add(1, Ordering::SeqCst);
        }
        self.deliver_save();
    }

    pub(super) fn deliver_save(&self) -> bool {
        let hold = self.saved.lock().hold();
        self.deliver(Msg::SaveChoice { hold })
    }
}

impl Worker {
    pub(super) fn save_choice(&mut self, hold: u64) {
        self.hold = self.hold.max(hold);
        if self.client.saved.lock().waits_for(self.hold) {
            self.persist();
        }
        self.client.write_saved();
    }

    pub(super) fn release_held(&self) {
        let released = {
            let mut saved = self.client.saved.lock();
            let released = saved.release(self.hold);
            if released {
                self.client.revision.fetch_add(1, Ordering::SeqCst);
            }
            released
        };
        if released {
            self.client.write_saved();
        }
    }
}
