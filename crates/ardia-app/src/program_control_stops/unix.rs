pub(super) fn publish_error_counter(code: i64) -> &'static str {
    match code {
        1 | 13 => "cli_control_publish_error_access_denied",
        _ => "cli_control_publish_error_other",
    }
}
