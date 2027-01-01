pub fn is_web_authority_scheme(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("http")
        || scheme.eq_ignore_ascii_case("https")
        || scheme.eq_ignore_ascii_case("ws")
        || scheme.eq_ignore_ascii_case("wss")
        || scheme.eq_ignore_ascii_case("ftp")
}

pub fn trim_scheme_separators<'a>(scheme: &str, rest: &'a str) -> &'a str {
    if is_web_authority_scheme(scheme) {
        rest.trim_start_matches(['/', '\\'])
    } else {
        rest
    }
}

pub fn split_authority(rest: &str) -> (&str, &str) {
    rest.find(['/', '\\', '?', '#'])
        .and_then(|at| rest.split_at_checked(at))
        .unwrap_or((rest, ""))
}

pub fn split_scheme_authority<'a>(scheme: &str, rest: &'a str) -> (&'a str, &'a str) {
    split_authority(trim_scheme_separators(scheme, rest))
}
