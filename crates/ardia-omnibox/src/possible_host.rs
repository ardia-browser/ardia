use percent_encoding::percent_decode_str;

pub(crate) fn maps_to_a_host(name: &[u8]) -> bool {
    name.is_ascii() || idna::domain_to_ascii_cow(name, idna::AsciiDenyList::URL).is_ok()
}

pub(crate) fn holds_a_host(after_scheme: &str) -> bool {
    let from_user = after_scheme.trim_start_matches(['/', '\\']);
    let authority = from_user.split(['/', '\\', '?', '#']).next();
    let host = authority.and_then(|text| text.rsplit('@').next()?.split(':').next());
    host.is_none_or(|host| maps_to_a_host(&percent_decode_str(host).collect::<Vec<u8>>()))
}
