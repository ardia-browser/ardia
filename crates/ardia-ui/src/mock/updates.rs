use super::MockUiHost;
use crate::host::UpdateNotice;

impl MockUiHost {
    pub fn set_updater(&self, updater: Option<crate::host::UpdaterState>) {
        self.recorded.lock().updater = updater;
    }

    pub fn set_pending_update(&self, pending: Option<crate::host::PendingUpdate>) {
        self.recorded.lock().pending_update = pending;
        self.signal.emit(crate::host_data::HostTopics::UPDATES);
    }

    pub fn set_update_notice(&self, notice: Option<crate::host::UpdateNotice>) {
        self.recorded.lock().update_notice = notice;
        self.signal.emit(crate::host_data::HostTopics::UPDATES);
    }

    pub(super) fn recorded_notice(&self) -> Option<UpdateNotice> {
        let recorded = self.recorded.lock();
        recorded.update_notice.or_else(|| {
            recorded
                .pending_update
                .as_ref()
                .map(|update| UpdateNotice::of_pending(update, false))
        })
    }
}
