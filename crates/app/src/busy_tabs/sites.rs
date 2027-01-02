use state::public_suffixes::{is_public_suffix, site_covers};
use std::net::Ipv6Addr;

const NAME_CHARS: usize = 24;

fn web_parts(address: &str) -> Option<(String, String)> {
    let url = url::Url::parse(address).ok()?;
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = match url.host()? {
        url::Host::Ipv6(ip) => format!("[{ip}]"),
        other => other.to_string().trim_end_matches('.').to_ascii_lowercase(),
    };
    Some((scheme.to_owned(), host))
}

pub fn site_to_keep_active(address: &str) -> Option<String> {
    let (_, host) = web_parts(address)?;
    let site = host.trim_start_matches("www.").to_owned();
    (!site.is_empty()).then_some(site)
}

fn label_chars(label: &str) -> bool {
    !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn rule_matches(rule: &str, page_scheme: &str, page_host: &str) -> bool {
    let rule = rule.trim().to_lowercase();
    let (scheme, rest) = match rule.split_once("://") {
        Some((scheme @ ("http" | "https"), rest)) => (Some(scheme.to_owned()), rest.to_owned()),
        Some(_) => return false,
        None => (None, rule.clone()),
    };
    let rest = rest.strip_suffix('/').unwrap_or(&rest);
    if scheme
        .as_deref()
        .is_some_and(|scheme| scheme != page_scheme)
    {
        return false;
    }
    if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        let shape = !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b':');
        let canonical = inner
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| ip.to_string() == inner);
        return shape && canonical && page_host == rest;
    }
    let (exact, rest) = match rest.strip_prefix('.') {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let kept = rest.strip_suffix('.').unwrap_or(rest);
    if !kept.split('.').all(label_chars) {
        return false;
    }
    if exact {
        page_host == kept
    } else {
        site_covers(kept, page_host)
    }
}

pub fn kept_active(address: &str, rules: &[String]) -> bool {
    let Some((scheme, host)) = web_parts(address) else {
        return false;
    };
    rules.iter().any(|rule| rule_matches(rule, &scheme, &host))
}

pub fn engine_rules(rules: &[String]) -> Vec<String> {
    rules
        .iter()
        .flat_map(|rule| own_site_rules(rule).unwrap_or_else(|| vec![rule.clone()]))
        .collect()
}

fn own_site_rules(rule: &str) -> Option<Vec<String>> {
    let rule = rule.trim();
    let (scheme, rest) = rule.split_at(rule.find("://").map_or(0, |at| at + 3));
    let (host, tail) = rest.split_at(rest.find([':', '/', '\\', '?', '#']).unwrap_or(rest.len()));
    if host.starts_with('.') || host.contains('*') {
        return None;
    }
    let Ok(url::Host::Domain(site)) = url::Host::parse(host.trim_end_matches('.')) else {
        return None;
    };
    is_public_suffix(&site).then(|| {
        vec![
            format!("{scheme}.{site}{tail}"),
            format!("{scheme}www.{site}{tail}"),
        ]
    })
}

pub fn toast_name(raw: &str) -> String {
    let mut clean = String::with_capacity(raw.len());
    let mut space = false;
    for c in raw.chars() {
        let blank = c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '\u{00AD}' | '\u{2028}' | '\u{2029}');
        if blank {
            space = true;
            continue;
        }
        if space && !clean.is_empty() {
            clean.push(' ');
        }
        space = false;
        clean.push(c);
    }
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() > NAME_CHARS {
        let cut: String = chars[..NAME_CHARS - 1].iter().collect();
        format!("{}…", cut.trim_end())
    } else {
        clean
    }
}

pub fn warning_title(names: &[String], site: Option<&str>) -> String {
    match names {
        [one] => format!("“{one}” is using a lot of power"),
        many => format!(
            "{} {} tabs are using a lot of power",
            many.len(),
            site.map(toast_name)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "background".into())
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COVERAGE: &str = include_str!("../../../browsing/tests/vectors/site-coverage.json");

    fn rules(rules: &[&str]) -> Vec<String> {
        rules.iter().map(|&rule| rule.to_owned()).collect()
    }

    #[test]
    fn keeping_a_site_active_keeps_only_that_site_active() {
        let rows: Vec<std::collections::HashMap<String, Vec<String>>> =
            serde_json::from_str(COVERAGE).unwrap();
        assert!(rows.len() > 9);
        for row in &rows {
            for stored in &row["stored"] {
                let site = site_to_keep_active(&format!("https://{stored}/")).unwrap();
                for (key, kept) in [("off", true), ("on", false)] {
                    for host in &row[key] {
                        assert_eq!(
                            kept_active(&format!("https://{host}/"), std::slice::from_ref(&site)),
                            kept,
                            "{stored} {host}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_rule_typed_with_its_www_or_scheme_keeps_only_that_site_active() {
        assert!(kept_active("https://www.com/", &rules(&["www.com"])));
        assert!(!kept_active("https://example.com/", &rules(&["www.com"])));
        assert!(kept_active(
            "https://www.co.uk/",
            &rules(&["https://co.uk/"])
        ));
        assert!(!kept_active(
            "https://a.co.uk/",
            &rules(&["https://co.uk/"])
        ));
        assert!(!kept_active("https://www.com/", &rules(&[".com"])));
    }

    #[test]
    fn the_engine_is_told_to_keep_the_same_sites() {
        for (rule, sent) in [
            ("com", &[".com", "www.com"][..]),
            ("CO.UK.", &[".co.uk", "www.co.uk"]),
            (
                "https://github.io/",
                &["https://.github.io/", "https://www.github.io/"],
            ),
            ("localhost:3000", &[".localhost:3000", "www.localhost:3000"]),
            ("公司.cn", &[".xn--55qx5d.cn", "www.xn--55qx5d.cn"]),
            ("www.com", &["www.com"]),
            ("example.com", &["example.com"]),
            ("https://example.co.uk/a", &["https://example.co.uk/a"]),
            (".com", &[".com"]),
            (".other.ck", &[".other.ck"]),
            ("*", &["*"]),
            ("[*.]example.com", &["[*.]example.com"]),
            ("[::1]", &["[::1]"]),
            ("127.0.0.1", &["127.0.0.1"]),
            ("", &[""]),
        ] {
            assert_eq!(engine_rules(&rules(&[rule])), sent, "{rule:?}");
        }
    }
}
