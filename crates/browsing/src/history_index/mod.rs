use omnibox::safety::LONGEST_URL;

use crate::history::DAY_MS;
use crate::url::is_syncable_url;

mod page;
mod query;
mod rules;
mod snippet;
mod text;
pub use page::{MatchedPart, PageText, PageView, put_text, take_text};
pub use query::{ParsedQuery, QueryScope, lookup_keys, parse_full_text_query};
pub use rules::{
    IndexRule, IndexRules, MAX_RULE_BYTES, MAX_RULES, RuleError, RuleKind, admits, check_rules,
    normalize_rules,
};
pub use snippet::{SnippetPart, extract_snippet};
pub use text::{IndexKey, clamp_indexed_text, find_folded, text_matches_terms, with_index_keys};

pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const KEEP_FOREVER: u32 = 0;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const MAX_HOST_BYTES: usize = 253;
pub const MAX_INDEXED_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_KEYS_PER_DOC: usize = 32 * 1024;
pub const MAX_QUERY_TERMS: usize = 8;
pub const MAX_SNIPPET_CHARS: usize = 180;
pub const PREFIX_MIN_CHARS: usize = 3;
pub const PREFIX_MAX_CHARS: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HitKind {
    #[default]
    Page,
    Post,
    Link,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FullTextHit {
    pub kind: HitKind,
    pub url: String,
    pub title: String,
    pub visited_ms: i64,
    pub snippet: Vec<SnippetPart>,
    pub source_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexStats {
    pub pages: u64,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndexStatus {
    #[default]
    Off,
    Opening,
    Ready,
    KeyUnavailable,
    Unavailable,
}

#[must_use]
pub const fn valid_retention_days(days: u32) -> bool {
    days >= MIN_RETENTION_DAYS && days <= MAX_RETENTION_DAYS
}

#[must_use]
pub const fn valid_retention_setting(days: u32) -> bool {
    days == KEEP_FOREVER || valid_retention_days(days)
}

#[must_use]
pub const fn clamp_retention_days(days: u32) -> u32 {
    if days < MIN_RETENTION_DAYS {
        MIN_RETENTION_DAYS
    } else if days > MAX_RETENTION_DAYS {
        MAX_RETENTION_DAYS
    } else {
        days
    }
}

#[must_use]
pub const fn retention_cutoff_ms(now_ms: i64, retention_days: u32) -> i64 {
    let span = (clamp_retention_days(retention_days) as i64).saturating_mul(DAY_MS);
    now_ms.saturating_sub(span)
}

#[must_use]
pub const fn expiry_cutoff_ms(now_ms: i64, retention_setting: u32) -> i64 {
    if retention_setting == KEEP_FOREVER {
        i64::MIN
    } else {
        retention_cutoff_ms(now_ms, retention_setting)
    }
}

#[must_use]
pub const fn retention_tightened(before: u32, after: u32) -> bool {
    after != KEEP_FOREVER && (before == KEEP_FOREVER || after < before)
}

#[must_use]
pub fn canonical_url(url: &str) -> &str {
    let trimmed = url.trim();
    let Some((base, fragment)) = trimmed.split_once('#') else {
        return trimmed;
    };
    let route = fragment
        .split_once(":~:")
        .map_or(fragment, |(route, _)| route);
    if !(route.starts_with('!') || route.contains('/')) {
        return base;
    }
    trimmed
        .get(..base.len() + 1 + route.len())
        .unwrap_or(trimmed)
}

fn is_valid_host(host: &str) -> bool {
    if host.is_empty()
        || host.len() > MAX_HOST_BYTES
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
    {
        return false;
    }
    host.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[must_use]
pub fn normalize_site(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches("*.");
    let parsed = if trimmed.contains("://") {
        url::Url::parse(trimmed)
    } else {
        url::Url::parse(&format!("http://{trimmed}"))
    }
    .ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?.trim_matches('.').to_ascii_lowercase();
    is_valid_host(&host).then_some(host)
}

#[must_use]
pub fn url_host(url: &str) -> Option<String> {
    let clean = canonical_url(url);
    if !is_syncable_url(clean) || clean.len() > LONGEST_URL || clean.chars().any(char::is_control) {
        return None;
    }
    let parsed = url::Url::parse(clean).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    is_valid_host(&host).then_some(host)
}

#[must_use]
pub fn host_suffixes(host: &str) -> Vec<&str> {
    if !is_valid_host(host) {
        return Vec::new();
    }
    std::iter::successors(Some(host), |rest| {
        rest.split_once('.').map(|(_, parent)| parent)
    })
    .collect()
}

#[must_use]
pub fn host_matches_domain(host: &str, domain: &str) -> bool {
    if host.is_empty() || domain.is_empty() {
        return false;
    }
    if host.eq_ignore_ascii_case(domain) {
        return true;
    }
    let Some(prefix_len) = host.len().checked_sub(domain.len() + 1) else {
        return false;
    };
    host.as_bytes().get(prefix_len) == Some(&b'.')
        && host
            .as_bytes()
            .get(prefix_len + 1..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(domain.as_bytes()))
}

#[must_use]
pub fn is_eligible_page(url: &str, is_private: bool) -> bool {
    !is_private && url_host(url).is_some()
}

#[must_use]
pub fn is_url_indexable(url: &str, is_private: bool, rules: &IndexRules) -> bool {
    is_eligible_page(url, is_private) && rules.permits(url)
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn retention_cutoff_is_monotonic_and_bounded() {
        let now: i64 = kani::any();
        let d1: u32 = kani::any();
        let d2: u32 = kani::any();
        let c1 = clamp_retention_days(d1);
        let c2 = clamp_retention_days(d2);
        assert!(valid_retention_days(c1));
        assert!(valid_retention_days(c2));
        let cut1 = retention_cutoff_ms(now, d1);
        let cut2 = retention_cutoff_ms(now, d2);
        assert!(cut1 <= now);
        assert!(cut2 <= now);
        if c1 <= c2 {
            assert!(cut2 <= cut1);
        }
    }

    #[kani::proof]
    fn keeping_forever_expires_nothing_and_tightening_only_raises_the_cutoff() {
        let now: i64 = kani::any();
        let visited: i64 = kani::any();
        let before: u32 = kani::any_where(|d: &u32| valid_retention_setting(*d));
        let after: u32 = kani::any_where(|d: &u32| valid_retention_setting(*d));
        assert!(visited >= expiry_cutoff_ms(now, KEEP_FOREVER));
        let (old, new) = (expiry_cutoff_ms(now, before), expiry_cutoff_ms(now, after));
        if retention_tightened(before, after) {
            assert!(new >= old);
        } else {
            assert!(new <= old);
        }
    }

    #[kani::proof]
    #[kani::unwind(20)]
    fn private_and_non_http_urls_are_never_indexable() {
        let raw: [u8; 8] = kani::any();
        for byte in raw {
            kani::assume(byte.is_ascii());
        }
        if let Ok(url) = core::str::from_utf8(&raw) {
            assert!(!is_eligible_page(url, true));
        }
        assert!(!is_syncable_url("ardia://a"));
        assert!(!is_syncable_url("chrome://a"));
        assert!(!is_syncable_url("about:a"));
        assert!(!is_syncable_url("file:///a"));
        assert!(!is_valid_host("user:pass@a.b"));
        assert!(!is_valid_host(""));
        assert!(!is_valid_host(".a.b"));
        assert!(!is_valid_host("a..b"));
    }

    #[kani::proof]
    fn host_exclusion_never_crosses_label_boundaries() {
        assert!(host_matches_domain("example.com", "example.com"));
        assert!(host_matches_domain("docs.example.com", "example.com"));
        assert!(host_matches_domain("a.b.example.com", "example.com"));
        assert!(!host_matches_domain("notexample.com", "example.com"));
        assert!(!host_matches_domain("example.com.evil.org", "example.com"));
        assert!(!host_matches_domain("", "example.com"));
        assert!(!host_matches_domain("example.com", ""));
    }

    #[kani::proof]
    fn a_block_rule_always_beats_an_allow_rule() {
        let allowlist_empty: bool = kani::any();
        let allowed: bool = kani::any();
        assert!(!admits(allowlist_empty, allowed, true));
        assert_eq!(
            admits(allowlist_empty, allowed, false),
            allowlist_empty || allowed
        );
    }
}

#[cfg(test)]
mod tests;
