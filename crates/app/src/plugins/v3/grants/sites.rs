use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum PermissionList {
    Full,
    Summary,
}

impl PermissionList {
    pub(super) fn permissions(self, permissions: &[String]) -> Cow<'_, [String]> {
        match self {
            Self::Full => Cow::Borrowed(permissions),
            Self::Summary => Cow::Owned(summarized_permissions(permissions)),
        }
    }
}

pub(super) fn listed(items: &[impl AsRef<str>], limit: usize) -> String {
    let shown: Vec<&str> = items.iter().take(limit).map(AsRef::as_ref).collect();
    match items.len().saturating_sub(limit) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

fn names_a_site(pattern: &str) -> bool {
    let Some(("*" | "http" | "https", rest)) = pattern.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"*.-".contains(&byte);
    let named = host.split('.').filter(|label| !matches!(*label, "" | "*"));
    host.bytes().all(plain) && named.count() > 1
}

fn summarized_permissions(permissions: &[String]) -> Vec<String> {
    let mut short = Vec::new();
    let mut sites: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for permission in permissions {
        match permission.split_once(": ") {
            Some((key, site)) if names_a_site(site) => {
                sites.entry(key).or_default().push(site);
            }
            _ => short.push(permission.clone()),
        }
    }
    for (key, sites) in sites {
        short.push(format!("{key}: {}", listed(&sites, 6)));
    }
    short
}
