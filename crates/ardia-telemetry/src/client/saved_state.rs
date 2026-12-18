use super::{Client, Map, Msg, Ordering, Saved, Value, consent, store};

impl Client {
    pub(super) fn save(&self, patch: Map<String, Value>) {
        self.update_saved(|_| Some(patch));
    }

    pub(crate) fn with_saved<R>(&self, read: impl FnOnce(&Saved) -> R) -> R {
        read(&self.saved.lock())
    }

    pub(crate) fn update_saved(&self, update: impl FnOnce(&Saved) -> Option<Map<String, Value>>) {
        {
            let mut saved = self.saved.lock();
            let Some(patch) = update(&saved) else {
                return;
            };
            saved.apply(patch);
            self.revision.fetch_add(1, Ordering::SeqCst);
        }
        if self.publish() {
            consent::notify_period_change();
        }
    }

    pub(super) fn publish(&self) -> bool {
        let mut published = self.published.lock();
        let (revision, sharing, epoch) = {
            let saved = self.saved.lock();
            (
                self.revision.load(Ordering::SeqCst),
                saved.sharing(),
                saved.epoch(),
            )
        };
        if revision <= *published {
            return false;
        }
        *published = revision;
        let changed = self
            .scope
            .with(|scope| consent::publish_period_in(scope, sharing, epoch.as_deref()));
        if !self.deliver(Msg::SaveChoice) && !self.ending.load(Ordering::Acquire) {
            self.write_saved();
        }
        if changed {
            self.deliver(Msg::PeriodChanged);
        }
        changed
    }

    pub(super) fn write_saved(&self) -> bool {
        self.gate.write(|| self.write_saved_now()).unwrap_or(false)
    }

    pub(super) fn write_saved_now(&self) -> bool {
        let mut written = self.written.lock();
        let (revision, bytes) = {
            let saved = self.saved.lock();
            (self.revision.load(Ordering::SeqCst), saved.to_json())
        };
        if revision <= *written {
            return true;
        }
        let landed = store::write_atomic(&Saved::path(&self.dir), &bytes).is_ok();
        if landed {
            *written = revision;
        }
        landed
    }
}
