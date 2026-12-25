use super::MockUiHost;
use crate::host_data::HostTopics;

impl MockUiHost {
    pub fn set_global_shortcut(&self, offered: bool) {
        self.recorded.lock().no_global_shortcut = !offered;
    }

    pub fn refuse_shortcuts(&self, commands: &[&str]) {
        self.recorded.lock().refused_shortcuts = commands.iter().map(|id| id.to_string()).collect();
        self.signal.emit(HostTopics::SHORTCUTS);
    }
}
