pub(super) fn publish_error_counter(code: i64) -> &'static str {
    match code {
        5 => "cli_control_publish_error_access_denied",
        32 | 33 => "cli_control_publish_error_sharing_violation",
        _ => "cli_control_publish_error_other",
    }
}
