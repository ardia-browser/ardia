use crate::url::split_authority;

pub(crate) fn maps_to_a_host(name: &str) -> bool {
    name.is_ascii() || idna::domain_to_ascii_cow(name.as_bytes(), idna::AsciiDenyList::URL).is_ok()
}

pub(crate) fn holds_a_host(after_scheme: &str) -> bool {
    let (authority, _) = split_authority(after_scheme.trim_start_matches('/'));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    maps_to_a_host(host.split(':').next().unwrap_or(host))
}
