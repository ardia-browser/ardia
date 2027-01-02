use omnibox::suggest::IncrementalIndex;
use omnibox::{
    PageRow, SuggestOptions, Suggestion, SuggestionIndex, SuggestionResult, build_suggestions,
    built_in_engines,
};

const DAY: i64 = 86_400_000;
const NOW: i64 = 20_000 * DAY;
const WANTED: &str = "https://notes.example.org/d/42";
const SUGGESTED: [&str; 4] = ["atlas one", "atlas two", "atlas three", "atlas four"];

struct Page {
    url: String,
    title: &'static str,
    visits: u32,
    days_ago: i64,
}

fn page(url: impl Into<String>, title: &'static str, visits: u32, days_ago: i64) -> Page {
    Page {
        url: url.into(),
        title,
        visits,
        days_ago,
    }
}

fn listed(pages: &[Page]) -> Vec<Suggestion> {
    answer("atlas", pages, false).items
}

fn answer(typed: &str, pages: &[Page], website_first: bool) -> SuggestionResult {
    let rows = pages.iter().map(|page| PageRow {
        url: &page.url,
        title: page.title,
        favicon: None,
        visits: page.visits,
        last_visit: NOW - page.days_ago * DAY,
    });
    let full = SuggestionIndex::build(rows.clone(), []);
    let incremental = IncrementalIndex::build(rows, []);
    let engines = built_in_engines();
    let remote = SUGGESTED.map(str::to_owned);
    let mut options = SuggestOptions::new(&engines[0], NOW);
    options.website_first = website_first;
    options.prevent_inline = !website_first;
    options.remote = &remote;
    let result = build_suggestions(typed, &full, &[], &options);
    let incrementally = build_suggestions(typed, &incremental.ranking, &[], &options);
    assert_eq!(result, incrementally, "{typed}");
    result
}

fn page_urls(rows: &[Suggestion]) -> Vec<&str> {
    rows.iter()
        .filter(|row| matches!(row, Suggestion::Page { .. }))
        .filter_map(Suggestion::url)
        .collect()
}

#[test]
fn a_page_used_this_week_leads_old_pages_with_more_visits_wherever_they_match() {
    for (host, path, title) in [
        ("atlas", "", "Atlas home"),
        ("atlas", "", "Home"),
        ("docs", "atlas/", "Atlas guide"),
        ("docs", "atlas/", "The atlas guide"),
        ("docs", "atlas/", "Guide"),
        ("docs", "", "Atlas guide"),
        ("docs", "", "The atlas guide"),
    ] {
        let mut pages: Vec<_> = (0..8)
            .map(|n| {
                let visits = 12 + n % 5;
                let url = format!("https://{host}{n}.example.com/{path}");
                page(url, title, visits, 100 + i64::from(n) * 7)
            })
            .collect();
        pages.push(page(WANTED, "Team atlas", 6, 5));
        let rows = listed(&pages);
        let urls = page_urls(&rows);
        assert_eq!(
            urls.first(),
            Some(&WANTED),
            "{host} {path} {title}: {urls:?}"
        );
    }
}

#[test]
fn four_pages_visited_equally_often_this_week_list_the_latest_first() {
    let pages = [3, 2, 1, 0].map(|days| {
        let url = format!("https://notes{days}.example.org/");
        page(url, "Team atlas", 2, days)
    });
    let latest = [0, 1, 2].map(|days| format!("https://notes{days}.example.org/"));
    assert_eq!(page_urls(&listed(&pages)), latest);
}

#[test]
fn enter_still_opens_the_page_that_matches_well_when_a_weaker_match_is_used_more() {
    let strong = "https://docs.example.com/atlas/";
    let pages = [
        page(strong, "Atlas guide", 14, 120),
        page(WANTED, "Team atlas", 6, 5),
    ];
    let rows = answer("atlas", &pages, true).items;
    assert_eq!(rows[0].url(), Some(strong), "{rows:?}");
    assert_eq!(page_urls(&rows), [strong, WANTED]);
}

#[test]
fn many_weak_matches_used_lately_never_take_enter_from_the_page_that_matches_well() {
    let strong = "https://docs.example.com/atlas/";
    for (weak, first) in [(8, true), (9, false), (9, true), (40, false), (200, true)] {
        let mut pages: Vec<_> = (0..weak)
            .map(|n| {
                page(
                    format!("https://notes{n:03}.example.org/"),
                    "Team atlas",
                    10,
                    0,
                )
            })
            .collect();
        let at = if first { 0 } else { pages.len() };
        pages.insert(at, page(strong, "Atlas guide", 14, 120));
        let rows = answer("atlas", &pages, true).items;
        assert_eq!(rows[0].url(), Some(strong), "{weak} weak pages: {rows:?}");
        assert_eq!(page_urls(&rows).len(), 4, "{rows:?}");
    }
}

#[test]
fn a_site_used_far_more_still_completes_over_one_opened_today() {
    let pages = [
        page("https://atlas.example.com/", "Atlas", 90, 6),
        page("https://atlantic.example.com/", "Atlantic", 12, 0),
    ];
    let result = answer("atl", &pages, true);
    assert_eq!(result.completion, "as.example.com", "{:?}", result.items);
    assert_eq!(result.items[0].url(), Some("https://atlas.example.com/"));
}

#[test]
fn more_visits_or_a_later_visit_never_lower_a_page() {
    let visits = [1, 2, 5, 9, 10, 11, 40, 1_000, u32::MAX];
    let ages = [0, 1, 4, 5, 14, 15, 31, 32, 90, 91, 365, 366, 5_000];
    let first = |pages: [Page; 2]| {
        let rows = listed(&pages);
        page_urls(&rows).first().map(|url| (*url).to_owned())
    };
    let better = "https://better.example.com/";
    let worse = "https://worse.example.com/";
    for (at, &many) in visits.iter().enumerate() {
        for &few in &visits[..at] {
            for &age in &ages {
                let lead = first([
                    page(worse, "The atlas guide", few, age),
                    page(better, "The atlas guide", many, age),
                ]);
                assert_eq!(
                    lead.as_deref(),
                    Some(better),
                    "{many} over {few}, {age} days ago"
                );
            }
        }
        for &few in &visits[..=at] {
            for (late_at, &late) in ages.iter().enumerate() {
                for &early in &ages[late_at..] {
                    let lead = first([
                        page(better, "The atlas guide", many, late),
                        page(worse, "The atlas guide", few, early),
                    ]);
                    assert_eq!(
                        lead.as_deref(),
                        Some(better),
                        "{many} visits {late} days ago against {few} visits {early} days ago"
                    );
                }
            }
        }
    }
}

#[test]
fn a_bookmarked_leaf_never_visited_plain_completes_to_its_bookmark() {
    let row = |url, visits| PageRow {
        url,
        title: "Page",
        favicon: None,
        visits,
        last_visit: if visits == 0 { 0 } else { NOW - DAY },
    };
    let query = row("https://example.com/alpha?view=1", 100);
    let route = row("https://example.com/alpha#/inbox", 100);
    let team = row("https://example.com/alpine/team", 3);
    let bare = "https://example.com/alpha";
    let slashed = "https://example.com/alpha/";
    let engines = built_in_engines();
    let options = SuggestOptions::new(&engines[0], NOW);
    for (history, mark, completion, opened) in [
        (vec![query, team], Some(bare), "pha", Some(bare)),
        (vec![query, team], Some(slashed), "pha/", Some(slashed)),
        (vec![query], Some(bare), "pha", Some(bare)),
        (vec![route, team], Some(bare), "pha", Some(bare)),
        (vec![team], Some(bare), "pine/", None),
        (vec![query, team], None, "pine/", None),
    ] {
        let marks = mark.map(|url| row(url, 0));
        let full = SuggestionIndex::build(history.clone(), marks);
        let phone = IncrementalIndex::build(history, marks);
        for index in [&full, &phone.ranking] {
            let result = build_suggestions("example.com/al", index, &[], &options);
            assert_eq!(result.completion, completion, "{mark:?}");
            if opened.is_some() {
                assert_eq!(result.items.first().and_then(Suggestion::url), opened);
            }
        }
    }
}

#[test]
fn a_bookmarklet_that_reads_like_a_web_address_never_completes_it() {
    let row = |url, visits| PageRow {
        url,
        title: "Page",
        favicon: None,
        visits,
        last_visit: if visits == 0 { 0 } else { NOW - DAY },
    };
    let query = row("https://example.com/alpha?view=1", 100);
    let inbox = row("https://example.com/alpha/inbox", 100);
    let team = row("https://example.com/alpine/team", 3);
    let script = "javascript://%0Aalert(1)%2F%2F@example.com/alpha";
    let bare = "https://example.com/alpha";
    let engines = built_in_engines();
    let options = SuggestOptions::new(&engines[0], NOW);
    for (history, marks, completion, opened) in [
        (
            vec![query, team],
            vec![script],
            "pine/",
            "https://example.com/alpine/",
        ),
        (vec![query, team], vec![script, bare], "pha", bare),
        (
            vec![inbox, team],
            vec![script],
            "pha/",
            "https://example.com/alpha/",
        ),
    ] {
        let marks = marks.iter().map(|url| row(url, 0));
        let full = SuggestionIndex::build(history.clone(), marks.clone());
        let phone = IncrementalIndex::build(history, marks);
        for index in [&full, &phone.ranking] {
            let result = build_suggestions("example.com/al", index, &[], &options);
            assert_eq!(result.completion, completion, "{opened}");
            assert_eq!(result.items.first().and_then(Suggestion::url), Some(opened));
        }
    }
}

#[test]
fn redirect_visits_keep_tied_suggestions_in_the_same_order_as_a_fresh_index() {
    use omnibox::typed_redirects::{RedirectVisit, TypedRedirect, TypedRedirects};

    let mut redirects = TypedRedirects::default();
    let mut index = SuggestionIndex::default();
    let engines = built_in_engines();
    let mut options = SuggestOptions::new(&engines[0], NOW);
    options.prevent_inline = true;
    options.website_first = false;
    for (url, at) in [
        ("https://apple.test/", NOW - 1),
        ("https://apply.test/", NOW - 1),
        ("https://apple.test/", NOW),
    ] {
        let old = redirects.clone();
        assert!(redirects.upsert(
            "",
            RedirectVisit {
                url,
                target_url: "https://destination.example/",
                title: "Atlas",
                favicon: None,
                at,
                counts_visit: true,
            }
        ));
        let before: Vec<_> = old.of("").iter().map(TypedRedirect::row).collect();
        let after: Vec<_> = redirects.of("").iter().map(TypedRedirect::row).collect();
        assert_eq!(after[0].url, url);
        index.refresh_redirect_rows(&before, &after).unwrap();
        let full = SuggestionIndex::build_with_redirects([], after, []);
        for query in ["appl", "atlas"] {
            let fresh = build_suggestions(query, &full, &[], &options);
            if old.of("").len() == 1 {
                assert_eq!(
                    page_urls(&fresh.items),
                    ["https://apply.test/", "https://apple.test/"]
                );
            }
            assert_eq!(build_suggestions(query, &index, &[], &options), fresh);
        }
        assert_eq!(index, full);
    }
}

#[test]
fn redirect_permutations_leave_history_first_and_unused_bookmarks_last() {
    let [a, b, c, d, e] = [
        "https://apple.test/",
        "https://apply.test/",
        "https://apron.test/",
        "https://angle.test/",
        "https://arrow.test/",
    ]
    .map(|url| PageRow {
        url,
        title: "Atlas",
        favicon: None,
        visits: 1,
        last_visit: NOW,
    });
    let orders = [
        [a, b, c],
        [a, c, b],
        [b, a, c],
        [b, c, a],
        [c, a, b],
        [c, b, a],
    ];
    for history in [&[][..], &[b][..]] {
        for marks in [&[][..], &[d, c, e][..]] {
            let build = |rows: &[PageRow<'_>]| {
                SuggestionIndex::build_with_redirects(
                    history.iter().copied(),
                    rows.iter().copied(),
                    marks.iter().copied(),
                )
            };
            for before in orders {
                for after in orders {
                    for size in 0..=before.len() {
                        let mut index = build(&before[..size]);
                        index
                            .refresh_redirect_rows(&before[..size], &after)
                            .unwrap();
                        assert_eq!(index, build(&after));
                    }
                }
            }
        }
    }
}

#[test]
fn anchor_and_trailing_slash_variants_sum_visits_while_spa_routes_stay_separate() {
    let anchor_split = [
        page("https://example.com/alpha", "Alpha", 1, 0),
        page("https://example.com/alpine/team", "Alpine Team", 3, 1),
        page(
            "https://example.com/alpha#overview",
            "Alpha Overview",
            100,
            2,
        ),
    ];
    let anchor_result = answer("example.com/al", &anchor_split, true);
    assert_eq!(anchor_result.completion, "pha", "{:?}", anchor_result.items);
    assert!(!page_urls(&anchor_result.items).contains(&"https://example.com/alpha#overview"));

    let slash_split = [
        page("https://example.com/alpha", "Alpha", 1, 0),
        page("https://example.com/alpine/team", "Alpine Team", 3, 1),
        page("https://example.com/alpha/", "Alpha Slash", 100, 2),
    ];
    let slash_result = answer("example.com/al", &slash_split, true);
    assert_eq!(slash_result.completion, "pha", "{:?}", slash_result.items);
    assert!(!page_urls(&slash_result.items).contains(&"https://example.com/alpha/"));

    let spa_route = [
        page("https://example.com/alpha", "Alpha", 1, 0),
        page("https://example.com/alpine/team", "Alpine Team", 3, 1),
        page("https://example.com/alpha#/inbox", "Alpha Inbox", 100, 2),
        page(
            "https://example.com/alpha#!/settings",
            "Alpha Settings",
            50,
            3,
        ),
    ];
    let spa_result = answer("example.com/al", &spa_route, true);
    let spa_urls = page_urls(&spa_result.items);
    assert!(
        spa_urls.contains(&"https://example.com/alpha")
            && spa_urls.contains(&"https://example.com/alpha#/inbox")
            && spa_urls.contains(&"https://example.com/alpha#!/settings"),
        "{spa_urls:?}"
    );
    let spa_ranked = answer("alpha", &spa_route, false);
    assert_eq!(
        page_urls(&spa_ranked.items),
        [
            "https://example.com/alpha#/inbox",
            "https://example.com/alpha#!/settings",
            "https://example.com/alpha"
        ]
    );

    let duplicate_url = [
        page("https://example.com/alpha", "Alpha", 2, 0),
        page("https://example.com/alpha", "Alpha Again", 2, 0),
        page("https://example.com/alpine/team", "Alpine Team", 3, 1),
    ];
    let duplicate_result = answer("example.com/al", &duplicate_url, true);
    assert_eq!(
        duplicate_result.completion, "pine/",
        "{:?}",
        duplicate_result.items
    );

    let anchor_newest = [
        page("https://example.com/alpha#overview", "Alpha Overview", 1, 0),
        page("https://example.com/alpine/team", "Alpine Team", 3, 1),
        page("https://example.com/alpha", "Alpha", 100, 2),
    ];
    let anchor_newest_result = answer("example.com/al", &anchor_newest, true);
    assert_eq!(
        anchor_newest_result.completion, "pha",
        "{:?}",
        anchor_newest_result.items
    );
    assert_eq!(
        anchor_newest_result.items.first().and_then(Suggestion::url),
        Some("https://example.com/alpha")
    );
}
