use std::collections::BTreeSet;

use ardia_omnibox::safety::LONGEST_URL;

use crate::history::DAY_MS;
use crate::url::is_syncable_url;

pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const MAX_EXCLUDED_SITES: usize = 500;
pub const MAX_HOST_BYTES: usize = 253;
pub const MAX_INDEXED_TEXT_BYTES: usize = 128 * 1024;
pub const MAX_TOKENS_PER_DOC: usize = 4096;
pub const MAX_QUERY_TERMS: usize = 8;
pub const MAX_SNIPPET_CHARS: usize = 180;
pub const PREFIX_MIN_CHARS: usize = 3;
pub const PREFIX_MAX_CHARS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryScope {
    Global,
    Site(String),
    Url(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedQuery {
    pub scope: QueryScope,
    pub terms: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetPart {
    pub text: String,
    pub matched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullTextHit {
    pub url: String,
    pub title: String,
    pub visited_ms: i64,
    pub snippet: Vec<SnippetPart>,
}

#[must_use]
pub const fn valid_retention_days(days: u32) -> bool {
    days >= MIN_RETENTION_DAYS && days <= MAX_RETENTION_DAYS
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
pub fn canonical_url(url: &str) -> &str {
    let trimmed = url.trim();
    trimmed.split_once('#').map_or(trimmed, |(base, _)| base)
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
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

#[must_use]
pub fn normalize_excluded_site(raw: &str) -> Option<String> {
    let mut text = raw.trim().to_ascii_lowercase();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.to_owned();
            break;
        }
    }
    if let Some((authority, _)) = text.split_once(['/', '?', '#']) {
        text = authority.to_owned();
    }
    if text.contains('@') {
        return None;
    }
    if let Some((host, _)) = text.split_once(':') {
        text = host.to_owned();
    }
    let trimmed = text.trim_start_matches("*.").trim_matches('.');
    is_valid_host(trimmed).then(|| trimmed.to_owned())
}

#[must_use]
pub fn normalize_excluded_sites(sites: impl IntoIterator<Item = String>) -> Vec<String> {
    let unique: BTreeSet<String> = sites
        .into_iter()
        .filter_map(|site| normalize_excluded_site(&site))
        .collect();
    unique.into_iter().take(MAX_EXCLUDED_SITES).collect()
}

#[must_use]
pub fn url_host(url: &str) -> Option<String> {
    let clean = canonical_url(url);
    if !is_syncable_url(clean) || clean.len() > LONGEST_URL || clean.chars().any(char::is_control) {
        return None;
    }
    let after_scheme = clean.split_once("://")?.1;
    let authority = after_scheme
        .split_once(['/', '?', '#'])
        .map_or(after_scheme, |(head, _)| head);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        return None;
    } else {
        authority
            .split_once(':')
            .map_or(authority, |(head, _)| head)
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    is_valid_host(&lower).then_some(lower)
}

#[must_use]
pub fn host_suffixes(host: &str) -> Vec<String> {
    let lower = host.trim_matches('.').to_ascii_lowercase();
    if !is_valid_host(&lower) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut current = lower.as_str();
    loop {
        out.push(current.to_owned());
        let Some((_, rest)) = current.split_once('.') else {
            break;
        };
        current = rest;
    }
    out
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
pub fn is_host_excluded(host: &str, excluded: &[String]) -> bool {
    excluded
        .iter()
        .any(|domain| host_matches_domain(host, domain))
}

#[must_use]
pub fn is_url_indexable(url: &str, is_private: bool, excluded: &[String]) -> bool {
    if is_private {
        return false;
    }
    let Some(host) = url_host(url) else {
        return false;
    };
    !is_host_excluded(&host, excluded)
}

#[must_use]
pub fn parse_full_text_query(raw: &str) -> ParsedQuery {
    let mut scope = QueryScope::Global;
    let mut terms = Vec::new();
    for piece in raw.split_whitespace() {
        if let Some(site_raw) = piece
            .strip_prefix("site:")
            .or_else(|| piece.strip_prefix("SITE:"))
        {
            if let Some(site) = normalize_excluded_site(site_raw) {
                scope = QueryScope::Site(site);
            }
            continue;
        }
        if let Some(url_raw) = piece
            .strip_prefix("url:")
            .or_else(|| piece.strip_prefix("URL:"))
        {
            let clean = canonical_url(url_raw);
            if url_host(clean).is_some() {
                scope = QueryScope::Url(clean.to_owned());
            }
            continue;
        }
        for word in split_words(piece) {
            if terms.len() >= MAX_QUERY_TERMS {
                break;
            }
            if !terms.contains(&word) {
                terms.push(word);
            }
        }
    }
    ParsedQuery { scope, terms }
}

fn split_words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

#[must_use]
pub fn index_keys_for_text(title: &str, body: &str) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for word in split_words(title).chain(split_words(body)) {
        let char_count = word.chars().count();
        if char_count < 2 {
            continue;
        }
        if char_count == 2 {
            keys.insert(format!("w:{word}"));
        } else {
            let max_prefix = char_count.min(PREFIX_MAX_CHARS);
            let mut prefix = String::new();
            for (idx, ch) in word.chars().take(max_prefix).enumerate() {
                prefix.push(ch);
                if idx + 1 >= PREFIX_MIN_CHARS {
                    keys.insert(format!("p:{prefix}"));
                    if keys.len() >= MAX_TOKENS_PER_DOC {
                        return keys.into_iter().collect();
                    }
                }
            }
        }
        if keys.len() >= MAX_TOKENS_PER_DOC {
            break;
        }
    }
    keys.into_iter().collect()
}

#[must_use]
pub fn query_lookup_key(term: &str) -> Option<String> {
    let lower = term.to_lowercase();
    let count = lower.chars().count();
    if count < 2 {
        return None;
    }
    if count == 2 {
        return Some(format!("w:{lower}"));
    }
    let prefix: String = lower.chars().take(PREFIX_MAX_CHARS).collect();
    Some(format!("p:{prefix}"))
}

#[must_use]
pub fn text_matches_terms(title: &str, body: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let title_lower = title.to_lowercase();
    let body_lower = body.to_lowercase();
    terms
        .iter()
        .all(|term| title_lower.contains(term) || body_lower.contains(term))
}

#[must_use]
pub fn clamp_indexed_text(text: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in text.chars() {
        if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && out.len() < MAX_INDEXED_TEXT_BYTES {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        if out.len() + ch.len_utf8() > MAX_INDEXED_TEXT_BYTES {
            break;
        }
        out.push(ch);
        prev_space = false;
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn fold_with_source_map(text: &str) -> (Vec<char>, Vec<char>, Vec<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let mut folded = Vec::with_capacity(chars.len());
    let mut folded_to_src = Vec::with_capacity(chars.len());
    for (src_idx, ch) in chars.iter().enumerate() {
        for lc in ch.to_lowercase() {
            folded.push(lc);
            folded_to_src.push(src_idx);
        }
    }
    (chars, folded, folded_to_src)
}

#[must_use]
pub fn extract_snippet(text: &str, terms: &[String], max_chars: usize) -> Vec<SnippetPart> {
    let limit = max_chars.max(24);
    let clean = text.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    let (chars, folded, folded_to_src) = fold_with_source_map(clean);
    let lower: String = folded.iter().collect();
    let first_byte = terms
        .iter()
        .filter(|t| !t.is_empty())
        .filter_map(|term| lower.find(&term.to_lowercase()))
        .min();
    let center_char = first_byte.map_or(0, |byte_pos| {
        let folded_pos = lower.get(..byte_pos).map_or(0, |s| s.chars().count());
        folded_to_src.get(folded_pos).copied().unwrap_or(0)
    });
    let start = center_char.saturating_sub(limit / 3);
    let end = (start + limit).min(chars.len());
    let start = if end == chars.len() {
        end.saturating_sub(limit)
    } else {
        start
    };
    let mut window: String = chars.get(start..end).unwrap_or_default().iter().collect();
    if start > 0 {
        window.insert(0, '…');
    }
    if end < chars.len() {
        window.push('…');
    }
    highlight_window(&window, terms)
}

fn highlight_window(window: &str, terms: &[String]) -> Vec<SnippetPart> {
    if terms.is_empty() {
        return vec![SnippetPart {
            text: window.to_owned(),
            matched: false,
        }];
    }
    let (chars, folded, folded_to_src) = fold_with_source_map(window);
    let mut flags = vec![false; chars.len()];
    for term in terms {
        let needle: Vec<char> = term.to_lowercase().chars().collect();
        if needle.is_empty() || needle.len() > folded.len() {
            continue;
        }
        let max_start = folded.len() - needle.len();
        for i in 0..=max_start {
            let matches = folded
                .get(i..i + needle.len())
                .is_some_and(|slice| slice == needle.as_slice());
            if matches {
                for &src_idx in folded_to_src.get(i..i + needle.len()).unwrap_or_default() {
                    if let Some(flag) = flags.get_mut(src_idx) {
                        *flag = true;
                    }
                }
            }
        }
    }
    let mut parts: Vec<SnippetPart> = Vec::new();
    for (ch, matched) in chars.into_iter().zip(flags) {
        if let Some(last) = parts.last_mut().filter(|part| part.matched == matched) {
            last.text.push(ch);
        } else {
            parts.push(SnippetPart {
                text: ch.to_string(),
                matched,
            });
        }
    }
    parts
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
    #[kani::unwind(20)]
    fn private_and_non_http_urls_are_never_indexable() {
        let excluded: [String; 0] = [];
        let raw: [u8; 8] = kani::any();
        for byte in raw {
            kani::assume(byte.is_ascii());
        }
        if let Ok(url) = core::str::from_utf8(&raw) {
            assert!(!is_url_indexable(url, true, &excluded));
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_days_validation_and_cutoff() {
        assert_eq!(DEFAULT_RETENTION_DAYS, 30);
        assert!(!valid_retention_days(0));
        assert!(valid_retention_days(1));
        assert!(valid_retention_days(7));
        assert!(valid_retention_days(30));
        assert!(valid_retention_days(3650));
        assert!(!valid_retention_days(3651));
        let now = 100 * DAY_MS;
        assert_eq!(retention_cutoff_ms(now, 7), 93 * DAY_MS);
        assert_eq!(retention_cutoff_ms(now, 30), 70 * DAY_MS);
        assert_eq!(retention_cutoff_ms(now, 0), 99 * DAY_MS);
    }

    #[test]
    fn site_exclusion_normalization_and_matching() {
        assert_eq!(
            normalize_excluded_site("  HTTPS://Docs.Example.COM:8443/path?x=1 ").as_deref(),
            Some("docs.example.com")
        );
        assert_eq!(
            normalize_excluded_site("*.bank.com").as_deref(),
            Some("bank.com")
        );
        assert_eq!(normalize_excluded_site("user:pass@bank.com"), None);
        assert_eq!(normalize_excluded_site("not a host"), None);

        let excluded = normalize_excluded_sites([
            "https://bank.com/login".to_owned(),
            "BANK.COM".to_owned(),
            "mail.internal".to_owned(),
        ]);
        assert_eq!(excluded, vec!["bank.com", "mail.internal"]);
        assert!(!is_url_indexable(
            "https://bank.com/account",
            false,
            &excluded
        ));
        assert!(!is_url_indexable(
            "https://sub.bank.com/account",
            false,
            &excluded
        ));
        assert!(is_url_indexable(
            "https://mybank.com/account",
            false,
            &excluded
        ));
        assert!(!is_url_indexable(
            "https://mybank.com/account",
            true,
            &excluded
        ));
        assert!(!is_url_indexable("ardia://settings", false, &excluded));
        assert!(!is_url_indexable("file:///tmp/a.html", false, &excluded));
    }

    #[test]
    fn host_suffixes_walk_all_parent_domains() {
        assert_eq!(
            host_suffixes("a.b.example.com"),
            vec!["a.b.example.com", "b.example.com", "example.com", "com"]
        );
        let deep = host_suffixes("a.b.c.d.e.f.g.h.example.com");
        assert!(deep.iter().any(|suffix| suffix == "example.com"));
        assert_eq!(deep.last().map(String::as_str), Some("com"));
    }

    #[test]
    fn query_parser_extracts_site_and_url_scopes() {
        let global = parse_full_text_query("Rust encryption retention");
        assert_eq!(global.scope, QueryScope::Global);
        assert_eq!(global.terms, vec!["rust", "encryption", "retention"]);

        let site = parse_full_text_query("site:https://docs.rs/tokio async runtime");
        assert_eq!(site.scope, QueryScope::Site("docs.rs".to_owned()));
        assert_eq!(site.terms, vec!["async", "runtime"]);

        let url = parse_full_text_query("url:https://docs.rs/foo/bar#top lifetime");
        assert_eq!(
            url.scope,
            QueryScope::Url("https://docs.rs/foo/bar".to_owned())
        );
        assert_eq!(url.terms, vec!["lifetime"]);
    }

    #[test]
    fn snippet_highlights_matching_terms() {
        let parts = extract_snippet(
            "Ardia stores an encrypted full-text history index locally on disk.",
            &["encrypted".to_owned(), "index".to_owned()],
            120,
        );
        let matched: Vec<&str> = parts
            .iter()
            .filter(|part| part.matched)
            .map(|part| part.text.as_str())
            .collect();
        assert_eq!(matched, vec!["encrypted", "index"]);

        let parsed = parse_full_text_query("İstanbul");
        let prefix = "İ".repeat(40);
        let turkish = format!("{prefix} travel guide to İstanbul today");
        let unicode_parts = extract_snippet(&turkish, &parsed.terms, 40);
        let unicode_matched: Vec<&str> = unicode_parts
            .iter()
            .filter(|part| part.matched)
            .map(|part| part.text.as_str())
            .collect();
        assert_eq!(unicode_matched, vec!["İstanbul"]);
    }

    #[test]
    fn clamp_indexed_text_collapses_whitespace_and_caps_bytes() {
        assert_eq!(
            clamp_indexed_text("  hello\n\t  world\0!  "),
            "hello world!"
        );
        let giant = "a".repeat(MAX_INDEXED_TEXT_BYTES + 1024);
        assert_eq!(clamp_indexed_text(&giant).len(), MAX_INDEXED_TEXT_BYTES);
    }
}
