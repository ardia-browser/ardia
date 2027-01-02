use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

const LIST: &str = include_str!(
    "../../../mobile/shared/android/src/main/resources/com/ardia/blocking/public_suffix_list.dat"
);

static RULES: LazyLock<HashSet<Cow<'static, str>>> = LazyLock::new(|| {
    LIST.lines()
        .map(str::trim)
        .filter(|rule| !rule.is_empty() && !rule.starts_with("//"))
        .map(ascii_rule)
        .collect()
});

fn ascii_rule(rule: &'static str) -> Cow<'static, str> {
    if rule.is_ascii() {
        return Cow::Borrowed(rule);
    }
    url::Host::parse(rule).map_or(Cow::Borrowed(rule), |host| Cow::Owned(host.to_string()))
}

pub fn is_public_suffix(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let Some((_, parent)) = name.split_once('.') else {
        return true;
    };
    let listed = |rule: &str| RULES.contains(rule);
    listed(name)
        || listed(&format!("*.{name}"))
        || (listed(&format!("*.{parent}")) && !listed(&format!("!{name}")))
}

pub fn site_covers(site: &str, host: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .and_then(|below| below.strip_suffix('.'))
            .is_some_and(|below| {
                below == "www" || below.ends_with(".www") || !is_public_suffix(site)
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_shared_by_unrelated_sites_are_public_suffixes() {
        for name in [
            "com",
            "co.uk",
            "gov.uk",
            "github.io",
            "localhost",
            "other.ck",
            "example.sch.uk",
            "xn--55qx5d.cn",
        ] {
            assert!(is_public_suffix(name), "{name}");
        }
        for name in [
            "www.com",
            "example.com",
            "example.co.uk",
            "someone.github.io",
            "www.ck",
            "city.kawasaki.jp",
        ] {
            assert!(!is_public_suffix(name), "{name}");
        }
    }

    #[test]
    fn every_rule_is_spelled_as_page_hosts_are() {
        assert!(RULES.len() > 9_000);
        assert!(RULES.iter().all(|rule| rule.is_ascii()));
    }

    #[test]
    fn a_site_covers_what_is_under_it_unless_others_share_its_name() {
        for (site, host, covered) in [
            ("example.com", "example.com", true),
            ("example.com", "news.example.com", true),
            ("example.com", "notexample.com", false),
            ("com", "com", true),
            ("com", "www.com", true),
            ("com", "shop.www.com", true),
            ("com", "example.com", false),
            ("com", "wwww.com", false),
            ("com", "awww.com", false),
            ("www.com", "shop.www.com", true),
            ("www.com", "com", false),
            ("com.", "www.com.", true),
            ("com.", "example.com.", false),
            ("github.io.", "someone.github.io.", false),
            ("example.com.", "news.example.com.", true),
        ] {
            assert_eq!(site_covers(site, host), covered, "{site:?} {host:?}");
        }
    }
}
