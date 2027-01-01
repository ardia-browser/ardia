use super::{has_known_scheme, scheme_of, split_authority, web_tail};
use idna::uts46::{AsciiDenyList, Hyphens, Uts46};
use std::borrow::Cow;

pub(super) fn split_port(authority: &str) -> (&str, &str) {
    authority
        .rsplit_once(':')
        .filter(|(_, digits)| {
            (1..=5).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        })
        .and_then(|(bare, _)| authority.split_at_checked(bare.len()))
        .unwrap_or((authority, ""))
}

pub(super) fn with_uts46_host(input: &str) -> Cow<'_, str> {
    let web = web_tail(input);
    if web.is_none() && (scheme_of(input).is_some() || input.starts_with('/')) {
        return Cow::Borrowed(input);
    }
    let rest = web.unwrap_or(input);
    let (host, _) = split_port(split_authority(rest).0);
    if host.is_ascii() {
        return Cow::Borrowed(input);
    }
    let (mapped, valid) =
        Uts46::new().to_unicode(host.as_bytes(), AsciiDenyList::URL, Hyphens::Allow);
    let as_typed = mapped.chars().eq(host.chars().flat_map(char::to_lowercase));
    if valid.is_err() || as_typed || mapped.is_empty() {
        return Cow::Borrowed(input);
    }
    match (input.strip_suffix(rest), rest.strip_prefix(host)) {
        (Some(head), Some(tail)) => {
            let address = format!("{head}{mapped}{tail}");
            if web.is_none() && has_known_scheme(&address) {
                Cow::Borrowed(input)
            } else {
                Cow::Owned(address)
            }
        }
        _ => Cow::Borrowed(input),
    }
}
