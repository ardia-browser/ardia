use ardia_state::DataDir;
use ardia_state::launch_rescue::GuardNote;

pub(super) const RECORDS_FAILED_STARTS: bool = false;

pub(crate) fn note(_: &DataDir) -> Option<GuardNote> {
    None
}

#[cfg(test)]
mod tests {
    use super::DataDir;
    use crate::launch_guard::START_FAILURE;
    use crate::launch_guard::start_failure_tests::{
        a_start_removes_the_record, send, sharing_since_long_ago,
    };

    #[test]
    fn a_record_copied_from_a_windows_pc_is_left_alone() {
        assert!(!a_start_removes_the_record());
    }

    #[test]
    fn a_record_that_cannot_be_read_yet_is_kept() {
        let started = sharing_since_long_ago(true);
        let dir = DataDir::new(started.client.data_dir());
        let record = dir.path(START_FAILURE).unwrap();
        std::os::unix::fs::symlink(started.client.data_dir(), &record).unwrap();
        assert!(!send(&started, &dir));
        assert!(record.is_symlink());
    }
}
