use std::collections::BTreeMap;

use omnibox::suggest::page_key;
use proptest::prelude::*;

use super::*;

fn store_of(visits: &[(u8, bool, i64)]) -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    let tx = conn.transaction().unwrap();
    for (n, (page, titled, at)) in visits.iter().enumerate() {
        let title = if *titled {
            format!("Title {n}")
        } else {
            String::new()
        };
        record(
            &tx,
            &VisitInput {
                url: format!("https://p{page}.example/"),
                title,
                transition: Transition::Link,
                space_id: None,
                visited_ms: *at,
                is_private: false,
            },
        )
        .unwrap();
    }
    tx.commit().unwrap();
    conn
}

fn plan_of(conn: &Connection, sql: &str) -> String {
    let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let steps = statement.raw_query().mapped(|row| row.get::<_, String>(3));
    steps.map(Result::unwrap).collect::<Vec<_>>().join("; ")
}

fn plan_of_params<P: rusqlite::Params>(conn: &Connection, sql: &str, params: P) -> String {
    let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let steps = statement
        .query_map(params, |row| row.get::<_, String>(3))
        .unwrap();
    steps.map(Result::unwrap).collect::<Vec<_>>().join("; ")
}

#[test]
fn paging_seeks_to_the_cursor_and_walks_every_visit_once() {
    let visits: Vec<(u8, bool, i64)> = (0..90).map(|n| (n % 7, false, i64::from(n / 4))).collect();
    let conn = store_of(&visits);
    let all = page(&conn, None, &[], LONGEST_PAGE).unwrap();
    assert_eq!(all.len(), visits.len());
    let (mut walked, mut before) = (Vec::new(), None);
    loop {
        let next = page(&conn, before, &[], 7).unwrap();
        let Some(last) = next.last() else { break };
        before = Some(VisitCursor {
            visited_ms: last.visited_ms,
            id: last.id,
        });
        walked.extend(next);
    }
    assert_eq!(walked, all);
    let plan = plan_of(
        &conn,
        "SELECT id FROM visits WHERE (visited_ms, id) < (5, 5) ORDER BY visited_ms DESC, id DESC",
    );
    assert!(plan.starts_with("SEARCH visits"), "{plan}");
}

#[test]
fn deleting_a_bookmark_finds_its_children_through_an_index() {
    let conn = store_of(&[]);
    let plan = plan_of(&conn, "SELECT id FROM bookmarks WHERE parent_id = 'folder'");
    assert!(plan.contains("bookmarks_parent_id"), "{plan}");
}

fn expected(conn: &Connection, limit: usize) -> Vec<HistoryRow> {
    let mut by_url: BTreeMap<String, HistoryRow> = BTreeMap::new();
    for visit in newest(conn, u32::MAX).unwrap() {
        let row = by_url.entry(visit.url.clone()).or_insert(HistoryRow {
            url: visit.url.clone(),
            title: String::new(),
            visits: 0,
            last_visit_ms: visit.visited_ms,
        });
        row.visits += 1;
        if row.title.is_empty() {
            row.title.clone_from(&visit.title);
        }
    }
    let mut rows: Vec<HistoryRow> = by_url.into_values().collect();
    rows.sort_by(|a, b| {
        b.last_visit_ms
            .cmp(&a.last_visit_ms)
            .then_with(|| a.url.cmp(&b.url))
    });
    rows.truncate(limit);
    rows
}

fn expected_by_page_key(conn: &Connection, limit: usize) -> Vec<HistoryRow> {
    let mut by_key: BTreeMap<String, (HistoryRow, bool)> = BTreeMap::new();
    for visit in newest(conn, u32::MAX).unwrap() {
        let key = page_key(&visit.url);
        let non_anchor =
            !visit.url.contains('#') || !omnibox::suggest::route_of(&visit.url).is_empty();
        let (row, has_plain) = by_key.entry(key).or_insert((
            HistoryRow {
                url: visit.url.clone(),
                title: String::new(),
                visits: 0,
                last_visit_ms: visit.visited_ms,
            },
            non_anchor,
        ));
        row.visits += 1;
        if non_anchor && !*has_plain {
            row.url.clone_from(&visit.url);
            *has_plain = true;
        }
        if row.title.is_empty() {
            row.title.clone_from(&visit.title);
        }
    }
    let mut rows: Vec<HistoryRow> = by_key.into_values().map(|(row, _)| row).collect();
    rows.sort_by(|a, b| {
        b.last_visit_ms
            .cmp(&a.last_visit_ms)
            .then_with(|| a.url.cmp(&b.url))
    });
    rows.truncate(limit);
    rows
}

#[test]
fn a_site_is_named_as_the_history_row_names_it() {
    for (url, site) in [
        ("https://www./", "www"),
        ("https://www/", "www"),
        ("https://www.www./", "www"),
        ("https://www.example./", "example"),
        ("https://www.www.example/", "example"),
        ("https://www.www.www.example/", "www.example"),
        (r"https://a.example\@b.example/", "a.example"),
        ("https://./", ""),
        ("https://a.example ", "a.example "),
        ("https://a.example", "a.example"),
        ("https://[::1]:8080/", "[::1]"),
        ("about:blank#://a.example/", ""),
    ] {
        assert_eq!(site_of(url), site, "{url}");
    }
}

const VARIANT_URLS: &[&str] = &[
    "https://a.example/page",
    "https://a.example/page/",
    "https://a.example/page//",
    "https://a.example/page#",
    "https://a.example/page#!",
    "https://a.example/page#intro",
    "https://a.example/page/#details",
    "https://a.example/page//#top",
    "https://a.example/page#/inbox",
    "https://a.example/page/#/inbox",
    "https://a.example/page//#/inbox",
    "https://a.example/page#/a#b",
    "https://a.example/page#a#/b",
    "https://a.example/page#!/settings",
    "https://a.example/page/#!/settings",
    "https://a.example/page?tab=1",
    "https://a.example/page?tab=1#top",
    "https://a.example/page?tab=1/#top",
    "https://a.example/other",
    "https://a.example/other/",
];

fn store_of_variants(visits: &[(usize, bool, i64)]) -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    let tx = conn.transaction().unwrap();
    for (n, (url, titled, at)) in visits.iter().enumerate() {
        let title = if *titled {
            format!("Title {n}")
        } else {
            String::new()
        };
        record(
            &tx,
            &VisitInput {
                url: VARIANT_URLS[*url].to_owned(),
                title,
                transition: Transition::Link,
                space_id: None,
                visited_ms: *at,
                is_private: false,
            },
        )
        .unwrap();
    }
    tx.commit().unwrap();
    conn
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn the_sql_summary_matches_a_walk_over_every_visit(
        visits in prop::collection::vec((0u8..24, any::<bool>(), 0i64..40), 0..120),
        limit in 0u32..30,
    ) {
        let conn = store_of(&visits);
        let all = expected(&conn, usize::MAX);
        prop_assert_eq!(summary(&conn, limit).unwrap(), expected(&conn, limit as usize));
        prop_assert_eq!(summary_by_scan(&conn, limit).unwrap(), expected(&conn, limit as usize));
        prop_assert_eq!(summary_by_seek(&conn, limit).unwrap(), expected(&conn, limit as usize));
        for row in &all {
            prop_assert_eq!(summary_of(&conn, &row.url).unwrap(), Some(row.clone()));
        }
        prop_assert_eq!(summary_of(&conn, "https://missing.example/").unwrap(), None);
    }

    #[test]
    fn the_page_key_summary_matches_a_walk_over_every_visit(
        visits in prop::collection::vec((0usize..VARIANT_URLS.len(), any::<bool>(), 0i64..40), 0..120),
        limit in 0u32..20,
    ) {
        let conn = store_of_variants(&visits);
        let all = expected_by_page_key(&conn, usize::MAX);
        prop_assert_eq!(
            page_key_summary(&conn, limit).unwrap(),
            expected_by_page_key(&conn, limit as usize)
        );
        for url in VARIANT_URLS {
            let want = all
                .iter()
                .find(|row| page_key(&row.url) == page_key(url))
                .cloned();
            prop_assert_eq!(page_key_summary_of(&conn, url).unwrap(), want);
        }
        prop_assert_eq!(page_key_summary_of(&conn, "https://missing.example/").unwrap(), None);
    }
}

#[test]
fn summary_of_uses_the_url_index_for_anchors_and_spa_routes() {
    let conn = store_of(&[]);
    let plain_plan = plan_of_params(
        &conn,
        SUMMARY_OF_DOCUMENT,
        params!["https://a.example/page"],
    );
    assert!(plain_plan.contains("visits_url_visited"), "{plain_plan}");
    assert!(!plain_plan.contains("SCAN visits"), "{plain_plan}");

    let route_plan = plan_of_params(
        &conn,
        SUMMARY_OF_ROUTE,
        params!["https://a.example/page", "#/inbox"],
    );
    assert!(route_plan.contains("visits_url_visited"), "{route_plan}");
    assert!(!route_plan.contains("SCAN visits"), "{route_plan}");

    let bang_route_plan = plan_of_params(
        &conn,
        SUMMARY_OF_ROUTE,
        params!["https://a.example/page", "#!/settings"],
    );
    assert!(
        bang_route_plan.contains("visits_url_visited"),
        "{bang_route_plan}"
    );
    assert!(
        !bang_route_plan.contains("SCAN visits"),
        "{bang_route_plan}"
    );
}

#[test]
fn summary_merges_anchors_and_trailing_slashes_while_keeping_spa_routes_separate() {
    let conn = store_with(&[
        visit_at(1, "https://a.example/page#intro", "Intro", 10),
        visit_at(2, "https://a.example/page/", "", 20),
        visit_at(3, "https://a.example/page#/inbox", "Inbox", 15),
        visit_at(4, "https://a.example/page/#/inbox", "", 25),
        visit_at(5, "https://a.example/page#!/settings", "Settings", 18),
        visit_at(6, "https://a.example/page/#!/settings", "", 30),
    ]);
    let rows = page_key_summary(&conn, 10).unwrap();
    assert_eq!(
        rows,
        vec![
            HistoryRow {
                url: "https://a.example/page/#!/settings".to_owned(),
                title: "Settings".to_owned(),
                visits: 2,
                last_visit_ms: 30,
            },
            HistoryRow {
                url: "https://a.example/page/#/inbox".to_owned(),
                title: "Inbox".to_owned(),
                visits: 2,
                last_visit_ms: 25,
            },
            HistoryRow {
                url: "https://a.example/page/".to_owned(),
                title: "Intro".to_owned(),
                visits: 2,
                last_visit_ms: 20,
            },
        ]
    );
    assert_eq!(
        page_key_summary_of(&conn, "https://a.example/page").unwrap(),
        Some(rows[2].clone())
    );
    assert_eq!(
        page_key_summary_of(&conn, "https://a.example/page#other").unwrap(),
        Some(rows[2].clone())
    );
    assert_eq!(
        page_key_summary_of(&conn, "https://a.example/page#/inbox").unwrap(),
        Some(rows[1].clone())
    );
    assert_eq!(
        page_key_summary_of(&conn, "https://a.example/page#!/settings").unwrap(),
        Some(rows[0].clone())
    );
}

#[test]
fn summary_preserves_fragment_variants_for_exact_url_deletion() {
    let one = "https://www.google.com/search?q=secret#one";
    let two = "https://www.google.com/search?q=secret#two";
    let mut conn = store_with(&[
        visit_at(1, one, "secret", 10),
        visit_at(2, two, "secret", 20),
    ]);
    let mut urls = Vec::new();
    for rows in every_summary(&conn, 10) {
        let found: Vec<&str> = rows.iter().map(|row| row.url.as_str()).collect();
        assert_eq!(found, vec![two, one]);
        urls = rows.into_iter().map(|row| row.url).collect();
    }
    let tx = conn.transaction().unwrap();
    let (removed, _) = delete_urls(&tx, &urls, None).unwrap();
    tx.commit().unwrap();
    assert_eq!(removed, 2);
    assert_eq!(summary(&conn, 10).unwrap(), Vec::<HistoryRow>::new());
    assert_eq!(
        page_key_summary(&conn, 10).unwrap(),
        Vec::<HistoryRow>::new()
    );
}

#[test]
fn page_key_summary_prefers_newest_non_anchor_url_when_anchor_is_newest() {
    let plain = "https://a.example/alpha";
    let anchored = "https://a.example/alpha#overview";
    let conn = store_with(&[
        visit_at(1, plain, "Alpha", 10),
        visit_at(2, anchored, "Alpha Overview", 20),
    ]);
    let want = HistoryRow {
        url: plain.to_owned(),
        title: "Alpha Overview".to_owned(),
        visits: 2,
        last_visit_ms: 20,
    };
    assert_eq!(page_key_summary(&conn, 10).unwrap(), vec![want.clone()]);
    assert_eq!(
        page_key_summary_of(&conn, plain).unwrap(),
        Some(want.clone())
    );
    assert_eq!(page_key_summary_of(&conn, anchored).unwrap(), Some(want));
}

#[test]
fn summary_skips_pure_bidi_title_on_newer_variant_and_keeps_summed_visits() {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    conn.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![1, "https://invoice.example/page#section", "Invoice \u{202e}1234", 10],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![2, "https://invoice.example/page/", "\u{202e}\u{2066}", 20],
    )
    .unwrap();
    let expected_row = HistoryRow {
        url: "https://invoice.example/page/".to_owned(),
        title: "Invoice 1234".to_owned(),
        visits: 2,
        last_visit_ms: 20,
    };
    assert_eq!(
        page_key_summary(&conn, 10).unwrap(),
        vec![expected_row.clone()]
    );
    for query in [
        "https://invoice.example/page",
        "https://invoice.example/page/",
        "https://invoice.example/page#section",
    ] {
        assert_eq!(
            page_key_summary_of(&conn, query).unwrap(),
            Some(expected_row.clone()),
            "{query}"
        );
    }
}

fn visit_at(id: i64, url: &str, title: &str, visited_ms: i64) -> Visit {
    Visit {
        id,
        url: url.to_owned(),
        title: title.to_owned(),
        visited_ms,
        space_id: None,
        transition: Transition::Link,
    }
}

fn store_with(visits: &[Visit]) -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    let tx = conn.transaction().unwrap();
    for visit in visits {
        insert_visit(&tx, visit).unwrap();
    }
    tx.commit().unwrap();
    conn
}

fn every_summary(conn: &Connection, limit: u32) -> [Vec<HistoryRow>; 3] {
    [
        summary(conn, limit).unwrap(),
        summary_by_scan(conn, limit.min(SUMMARY_LIMIT)).unwrap(),
        summary_by_seek(conn, limit.min(SUMMARY_LIMIT)).unwrap(),
    ]
}

#[test]
fn an_empty_newest_title_falls_back_to_the_newest_non_empty_one() {
    let url = "https://a.example/";
    let conn = store_with(&[
        visit_at(1, url, "Oldest", 10),
        visit_at(2, url, "Newer", 20),
        visit_at(3, url, "", 30),
    ]);
    let row = HistoryRow {
        url: url.to_owned(),
        title: "Newer".to_owned(),
        visits: 3,
        last_visit_ms: 30,
    };
    for rows in every_summary(&conn, 10) {
        assert_eq!(rows, vec![row.clone()]);
    }
    assert_eq!(summary_of(&conn, url).unwrap(), Some(row));
}

#[test]
fn equal_visit_times_take_the_title_of_the_highest_id() {
    let url = "https://tie.example/";
    let conn = store_with(&[
        visit_at(9, url, "Highest id", 50),
        visit_at(4, url, "Lower id", 50),
        visit_at(7, url, "Older", 40),
    ]);
    for rows in every_summary(&conn, 10) {
        assert_eq!(rows[0].title, "Highest id");
        assert_eq!(rows[0].visits, 3);
    }
    assert_eq!(summary_of(&conn, url).unwrap().unwrap().title, "Highest id");
}

#[test]
fn pages_without_any_title_report_an_empty_title() {
    let url = "https://untitled.example/";
    let conn = store_with(&[visit_at(1, url, "", 5), visit_at(2, url, "", 6)]);
    for rows in every_summary(&conn, 10) {
        assert_eq!(rows[0].title, "");
        assert_eq!(rows[0].visits, 2);
        assert_eq!(rows[0].last_visit_ms, 6);
    }
    assert_eq!(summary_of(&conn, url).unwrap().unwrap().title, "");
}

#[test]
fn equal_last_visits_order_by_url_and_limits_clamp_to_the_summary_limit() {
    let pages = SUMMARY_LIMIT + 7;
    let visits: Vec<Visit> = (0..pages)
        .map(|n| {
            visit_at(
                i64::from(n) + 1,
                &format!("https://p{n:05}.example/"),
                &format!("Page {n}"),
                i64::from(n / 3),
            )
        })
        .collect();
    let conn = store_with(&visits);
    let all = expected(&conn, usize::MAX);
    for limit in [
        0,
        1,
        2,
        3,
        400,
        MOST_SEEKED_SUMMARY,
        MOST_SEEKED_SUMMARY + 1,
        SUMMARY_LIMIT,
    ] {
        let wanted = all[..usize::try_from(limit).unwrap()].to_vec();
        for rows in every_summary(&conn, limit) {
            assert_eq!(rows, wanted);
        }
    }
    let clamped = all[..usize::try_from(SUMMARY_LIMIT).unwrap()].to_vec();
    for limit in [SUMMARY_LIMIT + 1, u32::MAX] {
        for rows in every_summary(&conn, limit) {
            assert_eq!(rows, clamped);
        }
    }
}

#[test]
fn site_of_trims_leading_backslash_and_slash_separators() {
    assert_eq!(site_of("https://\\user@example.com/x"), "example.com");
}

#[test]
fn mobile_history_strips_bidi_overrides_on_write_and_legacy_read() {
    let url = "https://invoice.example/";
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    let tx = conn.transaction().unwrap();
    let recorded = record(
        &tx,
        &VisitInput {
            url: url.to_owned(),
            title: "Invoice \u{202e}1234".to_owned(),
            transition: Transition::Typed,
            space_id: None,
            visited_ms: 10,
            is_private: false,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(recorded.title, "Invoice 1234");
    update_visit(&tx, recorded.id, None, Some("Order \u{2067}56")).unwrap();
    assert_eq!(by_id(&tx, recorded.id).unwrap().unwrap().title, "Order 56");
    amend(&tx, recorded.id, None, Some("Receipt \u{202e}78")).unwrap();
    insert_visit(
        &tx,
        &visit_at(99, "https://inserted.example/", "Bill \u{202e}90", 20),
    )
    .unwrap();
    tx.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![100, "https://legacy.example/", "Invoice \u{202e}1234", 30],
    )
    .unwrap();
    tx.commit().unwrap();

    assert_eq!(
        by_id(&conn, recorded.id).unwrap().unwrap().title,
        "Receipt 78"
    );
    assert_eq!(by_id(&conn, 99).unwrap().unwrap().title, "Bill 90");
    assert_eq!(by_id(&conn, 100).unwrap().unwrap().title, "Invoice 1234");
    assert_eq!(newest(&conn, 1).unwrap()[0].title, "Invoice 1234");
    assert_eq!(page(&conn, None, &[], 1).unwrap()[0].title, "Invoice 1234");
    assert_eq!(summary_by_seek(&conn, 1).unwrap()[0].title, "Invoice 1234");
    assert_eq!(summary_by_scan(&conn, 10).unwrap()[0].title, "Invoice 1234");
    assert_eq!(
        summary_of(&conn, "https://legacy.example/")
            .unwrap()
            .unwrap()
            .title,
        "Invoice 1234"
    );
}

#[test]
fn small_and_large_summaries_skip_pure_bidi_legacy_titles() {
    let url = "https://invoice.example/";
    let only_bidi_url = "https://only-bidi.example/";
    let mut conn = Connection::open_in_memory().unwrap();
    crate::schema::migrate(&mut conn).unwrap();
    conn.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![1, url, "Invoice", 10],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![2, url, "\u{202e}\u{2066}", 20],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO visits (id, url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, NULL, 'link')",
        params![3, only_bidi_url, "\u{202e}\u{2066}", 15],
    )
    .unwrap();

    let invoice_row = HistoryRow {
        url: url.to_owned(),
        title: "Invoice".to_owned(),
        visits: 2,
        last_visit_ms: 20,
    };
    let only_bidi_row = HistoryRow {
        url: only_bidi_url.to_owned(),
        title: String::new(),
        visits: 1,
        last_visit_ms: 15,
    };
    let wanted = vec![invoice_row.clone(), only_bidi_row.clone()];

    assert_eq!(summary(&conn, 10).unwrap(), wanted);
    assert_eq!(summary(&conn, MOST_SEEKED_SUMMARY + 1).unwrap(), wanted);
    for rows in every_summary(&conn, 10) {
        assert_eq!(rows, wanted);
    }
    assert_eq!(summary_of(&conn, url).unwrap(), Some(invoice_row));
    assert_eq!(
        summary_of(&conn, only_bidi_url).unwrap(),
        Some(only_bidi_row)
    );
}
