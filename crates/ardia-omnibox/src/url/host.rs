use super::{scheme_of, split_authority};

pub fn whole_host_of(url: &str) -> String {
    let Some(scheme) = scheme_of(url.trim()) else {
        return String::new();
    };
    let Some(rest) = url
        .trim()
        .strip_prefix(scheme)
        .and_then(|rest| rest.strip_prefix("://"))
    else {
        return String::new();
    };
    let (authority, _) = split_authority(rest);
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or(authority)
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.to_lowercase()
}

pub fn host_of(url: &str) -> String {
    let host = whole_host_of(url);
    host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
}
