use super::web_tail;
use std::borrow::Cow;

const BACKSLASH_IS_SLASH_SCHEMES: [&str; 6] = ["http", "https", "ws", "wss", "ftp", "file"];

pub(crate) fn split_authority(rest: &str) -> (&str, &str) {
    rest.find(['/', '?', '#'])
        .and_then(|at| rest.split_at_checked(at))
        .unwrap_or((rest, ""))
}

fn split_web_authority(rest: &str) -> (&str, &str) {
    rest.find(['/', '\\', '?', '#'])
        .and_then(|at| rest.split_at_checked(at))
        .unwrap_or((rest, ""))
}

pub(super) fn split_authority_of<'a>(scheme: &str, rest: &'a str) -> (&'a str, &'a str) {
    if BACKSLASH_IS_SLASH_SCHEMES
        .iter()
        .any(|s| s.eq_ignore_ascii_case(scheme))
    {
        split_web_authority(rest)
    } else {
        split_authority(rest)
    }
}

pub(super) fn without_dropped_whitespace(url: &str) -> Cow<'_, str> {
    if url.contains(['\t', '\n', '\r']) {
        Cow::Owned(url.replace(['\t', '\n', '\r'], ""))
    } else {
        Cow::Borrowed(url)
    }
}

pub(crate) fn web_origin(url: &str) -> Option<(&str, &str)> {
    let (_, tail) = split_web_authority(web_tail(url)?);
    url.split_at_checked(url.len() - tail.len())
}
