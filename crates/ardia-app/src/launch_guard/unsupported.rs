use ardia_state::DataDir;
use ardia_state::launch_rescue::GuardNote;

pub(super) const RECORDS_FAILED_STARTS: bool = false;

pub(crate) fn note(_: &DataDir) -> Option<GuardNote> {
    None
}

#[cfg(test)]
mod tests {
    use super::DataDir;
    use crate::launch_guard::start_failure_tests::{left_after_a_start, look};
    use crate::launch_guard::{CLAIMED, report_start_failure};
    use crate::telemetry::test_client::start_isolated;

    #[test]
    fn a_record_copied_from_a_windows_pc_is_left_alone() {
        let wait = std::time::Duration::from_millis(200);
        assert!(left_after_a_start(report_start_failure, wait));
    }

    #[test]
    fn a_record_that_cannot_be_read_yet_is_kept() {
        let started = start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        let record = dir.path(CLAIMED).unwrap();
        std::os::unix::fs::symlink(started.client.data_dir(), &record).unwrap();
        look(&started, &dir);
        assert!(record.is_symlink());
    }
}
