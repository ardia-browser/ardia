use ardia_state::DataDir;
use ardia_state::launch_rescue::GuardNote;

pub(super) const RECORDS_FAILED_STARTS: bool = false;

pub(crate) fn note(_: &DataDir) -> Option<GuardNote> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_record_copied_from_a_windows_pc_is_left_alone() {
        assert!(!crate::launch_guard::start_failure_tests::a_start_removes_the_record());
    }
}
