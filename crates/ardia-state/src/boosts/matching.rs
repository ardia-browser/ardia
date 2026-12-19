use super::text::js_trim;

pub const EVERY_SITE: &str = "*";

fn without_trailing_dot(host: &str) -> &str {
    host.strip_suffix('.').unwrap_or(host)
}

pub fn bare_host(host: &str) -> String {
    let lower = js_trim(host).to_lowercase();
    let bare = without_trailing_dot(&lower);
    bare.strip_prefix("www.").unwrap_or(bare).to_owned()
}

pub fn boost_domain(host: &str) -> String {
    bare_host(host)
}

pub fn host_matches(domain: &str, subdomains: bool, host: &str) -> bool {
    let domain = bare_host(domain);
    let lower = js_trim(host).to_lowercase();
    let host = without_trailing_dot(&lower);
    if domain.is_empty() || host.is_empty() {
        return false;
    }
    if domain == EVERY_SITE {
        return true;
    }
    if host == domain || host.strip_prefix("www.") == Some(domain.as_str()) {
        return true;
    }
    subdomains
        && host
            .strip_suffix(domain.as_str())
            .is_some_and(|rest| rest.ends_with('.'))
}
