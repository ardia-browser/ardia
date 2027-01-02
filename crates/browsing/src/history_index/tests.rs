use super::*;

fn owned(rules: &[&str]) -> Vec<String> {
    rules.iter().map(|rule| (*rule).to_owned()).collect()
}

fn rules(allow: &[&str], block: &[&str]) -> IndexRules {
    IndexRules::compile(&owned(allow), &owned(block))
}

fn terms(query: &str) -> Vec<String> {
    parse_full_text_query(query).terms
}

fn keys(title: &str, body: &str) -> Vec<(u8, String)> {
    let mut keys = with_index_keys(title, body, |keys| {
        keys.iter()
            .map(|key| (key.kind(), key.text().to_owned()))
            .collect::<Vec<_>>()
    });
    keys.sort();
    keys
}

fn finds(body: &str, query: &str) -> bool {
    let indexed = keys("", body);
    let terms = terms(query);
    !terms.is_empty()
        && terms.iter().all(|term| {
            lookup_keys(term)
                .iter()
                .all(|key| indexed.contains(&(key.kind(), key.text().to_owned())))
        })
        && text_matches_terms("", body, &terms)
}

#[test]
fn retention_days_validation_and_cutoff() {
    assert_eq!(DEFAULT_RETENTION_DAYS, 30);
    assert!(!valid_retention_days(0));
    assert!(valid_retention_setting(KEEP_FOREVER));
    for days in [1, 7, 30, 90, 365, 3650] {
        assert!(valid_retention_days(days) && valid_retention_setting(days));
    }
    assert!(!valid_retention_setting(3651));
    let now = 100 * DAY_MS;
    assert_eq!(retention_cutoff_ms(now, 7), 93 * DAY_MS);
    assert_eq!(retention_cutoff_ms(now, 30), 70 * DAY_MS);
    assert_eq!(retention_cutoff_ms(now, 0), 99 * DAY_MS);
    assert_eq!(expiry_cutoff_ms(now, KEEP_FOREVER), i64::MIN);
    assert!(retention_tightened(KEEP_FOREVER, 365));
    assert!(!retention_tightened(365, KEEP_FOREVER));
}

#[test]
fn sites_are_normalized_and_matched_on_label_boundaries() {
    assert_eq!(
        normalize_site("  HTTPS://Docs.Example.COM:8443/path?x=1 ").as_deref(),
        Some("docs.example.com")
    );
    assert_eq!(normalize_site("*.bank.com").as_deref(), Some("bank.com"));
    assert_eq!(
        normalize_site("münchen.example").as_deref(),
        Some("xn--mnchen-3ya.example")
    );
    assert_eq!(normalize_site("user:pass@bank.com"), None);
    assert_eq!(normalize_site("not a host"), None);
    assert_eq!(
        host_suffixes("a.b.example.com"),
        vec!["a.b.example.com", "b.example.com", "example.com", "com"]
    );
    assert_eq!(
        url_host(r"https://evil.example\@good.example/x").as_deref(),
        Some("evil.example")
    );
}

#[test]
fn only_plain_web_pages_are_eligible() {
    for url in [
        "ardia://settings",
        "chrome://history",
        "about:blank",
        "file:///tmp/a.html",
        "data:text/html,hello",
        "blob:https://example.com/1",
        "javascript:alert(1)",
        "chrome-extension://abc/page.html",
        "https://user:secret@example.com/",
        "",
    ] {
        assert!(!is_eligible_page(url, false), "{url}");
    }
    assert!(is_eligible_page("https://example.com/", false));
    assert!(!is_eligible_page("https://example.com/", true));
}

#[test]
fn canonical_urls_keep_routes_and_drop_anchors() {
    for (url, expected) in [
        ("https://a.example/p#top", "https://a.example/p"),
        ("https://a.example/p#:~:text=hi", "https://a.example/p"),
        ("https://a.example/#/inbox/1", "https://a.example/#/inbox/1"),
        ("https://a.example/#inbox/1", "https://a.example/#inbox/1"),
        ("https://a.example/#!room", "https://a.example/#!room"),
        (
            "https://a.example/#/inbox:~:text=hi",
            "https://a.example/#/inbox",
        ),
    ] {
        assert_eq!(canonical_url(url), expected);
    }
}

#[test]
fn glob_rules_cover_sites_subdomains_and_paths() {
    for (rule, hit, miss) in [
        (
            "example.com",
            "https://docs.example.com/a",
            "https://notexample.com/",
        ),
        (
            "*.example.com",
            "https://example.com/",
            "https://example.com.evil.org/",
        ),
        (
            "example.com/private",
            "https://example.com/private/x",
            "https://example.com/privateer",
        ),
        (
            "example.com/private*",
            "https://example.com/privateer",
            "https://example.com/public",
        ),
        (
            "https://example.com",
            "https://example.com/",
            "http://example.com/",
        ),
        (
            "mail*.example.com",
            "https://mail-eu.example.com/",
            "https://www.example.com/",
        ),
        (
            "example.com:8080",
            "http://example.com:8080/",
            "http://example.com/",
        ),
        (
            "x.com/*/status/*",
            "https://x.com/jane/status/1",
            "https://x.com/home",
        ),
        (
            "example.com/search?q=*",
            "https://example.com/search?q=a",
            "https://example.com/searchxq=a",
        ),
        (
            "*://*/admin",
            "https://any.example/admin",
            "https://any.example/",
        ),
    ] {
        let blocked = rules(&[], &[rule]);
        assert!(!blocked.permits(hit), "{rule} should block {hit}");
        assert!(blocked.permits(miss), "{rule} should leave {miss}");
    }
}

#[test]
fn a_site_rule_cannot_be_dodged_through_the_path_or_user_info() {
    let only = rules(&["example.com"], &[]);
    for url in [
        "https://evil.org/?u=https://example.com/",
        "https://evil.org/example.com",
        "https://evil.org#example.com/",
        "https://example.com.evil.org/",
    ] {
        assert!(!only.permits(url), "{url}");
    }
}

#[test]
fn a_block_rule_covers_every_way_to_write_the_same_site() {
    let blocked = rules(
        &[],
        &["example.com", "regex:^https://docs\\.bank\\.example/"],
    );
    for url in [
        "https://example.com./private",
        "https://EXAMPLE.com/",
        "https://example.com:443/",
        "https://www.example.com..//x",
        "https://docs.bank.example./a",
    ] {
        assert!(!blocked.permits(url), "{url}");
    }
    assert!(blocked.permits("https://example.community/"));
}

#[test]
fn a_rule_with_a_port_means_that_port_however_it_is_written() {
    for (rule, matching, other) in [
        (
            "https://example.com:443/private",
            "https://example.com/private",
            "https://example.com:8443/private",
        ),
        (
            "http://example.com:80",
            "http://example.com:80/a",
            "https://example.com/a",
        ),
        (
            "example.com:443",
            "https://example.com/",
            "http://example.com/",
        ),
        (
            "example.com:443",
            "http://example.com:443/",
            "http://example.com:80/",
        ),
        (
            "example.com:08080",
            "https://example.com:8080/",
            "https://example.com/",
        ),
    ] {
        let blocked = rules(&[], &[rule]);
        assert!(!blocked.permits(matching), "{rule} {matching}");
        assert!(blocked.permits(other), "{rule} {other}");
    }
    assert!(IndexRule::parse("example.com:70000").is_err());
    let allowed = rules(&["https://*:443/open"], &[]);
    assert!(allowed.permits("https://example.com/open"));
    assert!(allowed.permits("https://[::1]/open"));
    assert!(!allowed.permits("https://example.com:8443/open"));
    assert!(!allowed.permits("https://[::1]:8443/open"));
}

#[test]
fn text_and_links_cannot_reorder_what_a_person_reads() {
    let mut page = PageText::default();
    page.push(
        "payment to \u{202e}moc.live\u{2066}",
        Some("https://a.example/\u{202e}cod"),
    );
    assert_eq!(page.text(), "payment to moc.live");
    let mut bytes = Vec::new();
    page.encode(&mut bytes);
    let kept = String::from_utf8_lossy(&bytes);
    assert!(!kept.contains('\u{202e}') && !kept.contains("a.example"));
}

#[test]
fn a_rule_matches_an_address_however_its_path_is_written() {
    for (rule, matching) in [
        ("example.com/café*", "https://example.com/café/menu"),
        ("example.com/私密", "https://example.com/%E7%A7%81%E5%AF%86"),
        ("example.com?q=*", "https://example.com/?q=secret"),
        (
            "example.com/go?next=https://*",
            "https://example.com/go?next=https://a.example/",
        ),
        ("example.com/a", "https://example.com/a?b=1"),
        ("x.com/*/status/*", "https://x.com/jane/status/1"),
    ] {
        assert!(!rules(&[], &[rule]).permits(matching), "{rule} {matching}");
    }
    assert!(rules(&[], &["example.com/café*"]).permits("https://example.com/cafe"));
}

#[test]
fn the_same_words_behind_another_link_are_kept() {
    let encode = |page: &PageText| {
        let mut bytes = Vec::new();
        page.encode(&mut bytes);
        bytes
    };
    let mut before = PageText::default();
    before.push("Read more", Some("https://a.example/old"));
    before.push("Read", Some("https://a.example/new"));
    let mut now = PageText::default();
    now.push("Read more", Some("https://a.example/new"));
    let earlier = encode(&before);
    now.keep_earlier(&PageView::decode(&earlier).unwrap());
    let kept = encode(&now);
    let view = PageView::decode(&kept).unwrap();
    let links: Vec<_> = view.blocks().filter_map(|(_, href)| href).collect();
    assert_eq!(links, ["https://a.example/new", "https://a.example/old"]);
}

#[test]
fn repeated_links_leave_room_for_other_matches() {
    let mut page = PageText::default();
    for href in ["/1", "/1", "/1", "/2"] {
        page.push("quantum", Some(&format!("https://a.example{href}")));
    }
    let mut bytes = Vec::new();
    page.encode(&mut bytes);
    let view = PageView::decode(&bytes).unwrap();
    assert_eq!(view.matched("", &["quantum".to_owned()], 3).len(), 2);
}

#[test]
fn a_near_miss_repeated_all_over_a_page_stays_quick() {
    let (body, term) = ("аб".repeat(32_000), format!("{}в", "аб".repeat(12_000)));
    let started = std::time::Instant::now();
    assert_eq!(find_folded(&body, &term), None);
    let ascii = ("ab".repeat(100_000), format!("{}c", "ab".repeat(40_000)));
    assert_eq!(find_folded(&ascii.0, &ascii.1), None);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}

#[test]
fn a_word_ending_inside_an_expanded_letter_is_found() {
    assert_eq!(find_folded("ABİ", "abi"), Some(0..4));
    assert_eq!(find_folded("abi\u{307}", "abi"), Some(0..3));
}

#[test]
fn a_page_cannot_store_endless_link_addresses() {
    let mut page = PageText::default();
    let long = "a".repeat(3_000);
    for n in 0..MAX_LINKS {
        page.push(
            &format!("link {n}"),
            Some(&format!("https://a.example/{n}/{long}")),
        );
    }
    page.push(
        "one huge link",
        Some(&format!("https://a.example/{}", "b".repeat(20_000))),
    );
    let mut bytes = Vec::new();
    page.encode(&mut bytes);
    assert!(bytes.len() < 400 * 1024, "{} bytes", bytes.len());
    assert!(page.text().ends_with("one huge link"));
}

const MAX_LINKS: usize = 4_000;

#[test]
fn regex_rules_match_and_bad_ones_are_refused_with_a_reason() {
    let blocked = rules(&[], &[r"regex:^https://[^/]+/messages(/|$)"]);
    assert!(!blocked.permits("https://x.com/messages/1"));
    assert!(blocked.permits("https://x.com/home"));
    for (raw, reason) in [
        ("regex:(", "unclosed group"),
        ("regex:[a-", "unclosed character class"),
        (r"regex:(a)\1", "backreferences are not supported"),
        ("regex:", "Enter a site"),
        ("regex:(?:a{1000}){1000}", "too complex"),
        ("has space.com", "can’t contain spaces"),
        ("ftp://example.com", "Only http and https"),
        ("example.com:port", "port must be a number"),
        ("me@example.com", "user name"),
        (r"good.example\@evil.example", "Use / instead"),
    ] {
        let error = IndexRule::parse(raw).unwrap_err();
        assert!(error.reason.contains(reason), "{raw}: {}", error.reason);
    }
    assert!(IndexRule::parse(&"a".repeat(MAX_RULE_BYTES + 1)).is_err());
}

#[test]
fn block_rules_beat_allow_rules_and_broken_rules_fail_closed() {
    let both = rules(&["example.com"], &["example.com/private"]);
    assert!(both.permits("https://example.com/open"));
    assert!(!both.permits("https://example.com/private/1"));
    assert!(!both.permits("https://other.example/"));
    assert!(!rules(&["regex:("], &[]).permits("https://example.com/"));
    assert!(!rules(&["example.com", "regex:("], &[]).permits("https://example.com/"));
    assert!(!rules(&[], &["regex:(", "a.example"]).permits("https://example.com/"));
    assert!(rules(&[], &[]).permits("https://example.com/"));
}

#[test]
fn rule_lists_are_trimmed_deduplicated_and_capped() {
    assert_eq!(
        normalize_rules(&owned(&[" example.com ", "glob:example.com", "regex:^a"])).unwrap(),
        owned(&["example.com", "regex:^a"])
    );
    let many: Vec<String> = (0..=MAX_RULES).map(|i| format!("s{i}.example")).collect();
    assert!(check_rules(&many[..MAX_RULES]));
    assert!(!check_rules(&many));
    assert!(!check_rules(&owned(&["regex:("])));
}

#[test]
fn a_hostile_pattern_stays_linear() {
    let blocked = rules(&[], &[r"regex:^(a+)+$"]);
    let url = format!("https://example.com/{}!", "a".repeat(30_000));
    let started = std::time::Instant::now();
    assert!(blocked.permits(&url));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn query_parser_extracts_scopes() {
    let global = parse_full_text_query("Rust encryption retention");
    assert_eq!(global.scope, QueryScope::Global);
    assert_eq!(global.terms, vec!["rust", "encryption", "retention"]);
    let site = parse_full_text_query("Site:https://docs.rs/tokio async runtime");
    assert_eq!(site.scope, QueryScope::Site("docs.rs".to_owned()));
    assert_eq!(site.terms, vec!["async", "runtime"]);
    let url = parse_full_text_query("url:https://docs.rs/foo/bar#top lifetime");
    assert_eq!(
        url.scope,
        QueryScope::Url("https://docs.rs/foo/bar".to_owned())
    );
}

#[test]
fn search_syntax_and_odd_input_are_only_ever_words() {
    for raw in [
        "\"",
        "*",
        "(",
        "((a OR",
        "NEAR(a b)",
        "a AND",
        "-",
        "^",
        ":",
        "title:",
        "'; DROP",
        "\0",
        "a*b\"c",
        "site:",
        "url:",
        "site:\"",
        "🦀",
        "%",
        "_",
        "\u{202e}abc",
        "\u{feff}",
    ] {
        let parsed = parse_full_text_query(raw);
        assert!(
            parsed.terms.iter().all(|term| {
                !term.contains(['"', '*', '(', ')', '-', '^', ':', '\'', '%', '\0'])
            })
        );
        for term in &parsed.terms {
            assert!(!lookup_keys(term).is_empty(), "{raw}");
        }
    }
}

#[test]
fn words_are_found_by_prefix_across_scripts() {
    let body = "The Quantum Engine’s café in MÜNCHEN costs 42€, see C and Go. \
                全文検索エンジン は速い。 ภาษาไทย Привет ΟΔΟΣ İstanbul 한국어검색 launch 🚀 day";
    for query in [
        "quan",
        "QUANTUM",
        "engine",
        "caf",
        "café",
        "münch",
        "42",
        "c",
        "go",
        "検索",
        "全",
        "エンジン",
        "速",
        "ไทย",
        "прив",
        "οδος",
        "ΟΔΟΣ",
        "İstanbul",
        "검색",
        "🚀",
        "quantum launch",
    ] {
        assert!(finds(body, query), "{query}");
    }
    for query in ["uantum", "索検", "zebra", "🦀", "ngine"] {
        assert!(!finds(body, query), "{query}");
    }
}

#[test]
fn snippets_highlight_every_matching_word() {
    let marked = |text: &str, query: &str, size: usize| -> Vec<String> {
        extract_snippet(text, &terms(query), size)
            .into_iter()
            .filter(|part| part.matched)
            .map(|part| part.text)
            .collect()
    };
    assert_eq!(
        marked(
            "Ardia stores an encrypted full-text history index locally on disk.",
            "encrypted index",
            120
        ),
        vec!["encrypted", "index"]
    );
    let turkish = format!("{} travel guide to İstanbul today", "İ".repeat(40));
    assert_eq!(marked(&turkish, "İstanbul", 40), vec!["İstanbul"]);
    assert_eq!(marked("検索と検索", "検索", 40), vec!["検索", "検索"]);
    assert_eq!(
        marked("start art starting art", "art", 40),
        vec!["art", "art"]
    );
    let long = format!("{}needle{}", "word ".repeat(400), " tail".repeat(400));
    let parts = extract_snippet(&long, &terms("needle"), 60);
    let whole: String = parts.iter().map(|part| part.text.as_str()).collect();
    assert!(whole.starts_with('…') && whole.ends_with('…') && whole.contains("needle"));
    assert!(whole.chars().count() <= 62);
}

#[test]
fn clamping_collapses_whitespace_and_borrows_clean_text() {
    assert_eq!(
        clamp_indexed_text("  hello\n\t  world\0!  "),
        "hello world!"
    );
    assert_eq!(clamp_indexed_text("a\u{a0}\u{3000}b"), "a b");
    assert!(matches!(
        clamp_indexed_text("already clean — text"),
        std::borrow::Cow::Borrowed(_)
    ));
    let giant = "é".repeat(MAX_INDEXED_TEXT_BYTES);
    assert_eq!(clamp_indexed_text(&giant).len(), MAX_INDEXED_TEXT_BYTES);
}

#[test]
fn page_text_round_trips_and_knows_which_link_matched() {
    let mut page = PageText::default();
    assert!(page.push("Morning reading", None));
    assert!(page.push(
        "Quantum chips arrive",
        Some("https://news.example/chips#top")
    ));
    assert!(page.push("private link", Some("javascript:alert(1)")));
    assert!(!page.push("   ", None));
    let mut bytes = Vec::new();
    page.encode(&mut bytes);
    let view = PageView::decode(&bytes).unwrap();
    assert_eq!(view.text, page.text());
    assert_eq!(
        view.matched("", &terms("quantum chips"), 3),
        vec![MatchedPart::Link {
            text: "Quantum chips arrive",
            href: "https://news.example/chips"
        }]
    );
    assert_eq!(
        view.matched("", &terms("private"), 3),
        vec![MatchedPart::Page]
    );
    assert_eq!(
        view.matched("", &terms("reading quantum"), 3),
        vec![MatchedPart::Page]
    );
    assert_eq!(view.matched("", &terms("absent"), 3), vec![]);
    for cut in 0..bytes.len() {
        let _ = PageView::decode(&bytes[..cut]);
    }
}

#[test]
fn a_later_capture_keeps_unmounted_rows_and_drops_half_streamed_ones() {
    let encoded = |rows: &[&str]| {
        let mut page = PageText::default();
        for row in rows {
            page.push(row, None);
        }
        let mut bytes = Vec::new();
        page.encode(&mut bytes);
        bytes
    };
    let earlier = encoded(&["row one", "row two", "The answer is"]);
    let mut later = PageText::default();
    later.push("row two", None);
    later.push("row three", None);
    later.push("The answer is forty two", None);
    later.keep_earlier(&PageView::decode(&earlier).unwrap());
    assert_eq!(
        later.text(),
        "row two row three The answer is forty two row one"
    );
    let full = "x".repeat(MAX_INDEXED_TEXT_BYTES - 4);
    let mut bounded = PageText::plain(&full);
    bounded.keep_earlier(&PageView::decode(&earlier).unwrap());
    assert!(bounded.text().len() <= MAX_INDEXED_TEXT_BYTES);
}
