use super::*;
use crate::Core;
use crate::tests::config;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_eviction_rebuild_never_exposes_a_partial_patch() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let inner = &core.inner;
    {
        let _build = inner.omnibox.lock_build();
        let urls: Vec<_> = (0..INDEXED_HISTORY)
            .map(|n| format!("https://page{n}.example/"))
            .collect();
        let index = IncrementalIndex::build(
            urls.iter().map(|url| PageRow {
                url,
                title: "",
                favicon: None,
                visits: 1,
                last_visit: 1,
            }),
            [],
        );
        drop(installed(inner, index));
        let conn =
            rusqlite::Connection::open(dir.path().join("Core").join(mobile_store::DATABASE_FILE))
                .unwrap();
        conn.execute_batch("DROP TABLE bookmarks").unwrap();
        assert!(patched(inner, &urls[..2]).is_err());
        let slot = inner.omnibox.index.read();
        assert!(
            slot.is_none(),
            "a reader can still see {} pages after the first deletion",
            slot.as_ref().unwrap().ranking.len()
        );
    }
    core.close().await.unwrap();
}

fn typed(limit: u32) -> SuggestOptions {
    SuggestOptions {
        limit,
        now_ms: 10,
        current_tab_id: None,
        current_url: None,
        prevent_inline: false,
        remote: RemoteSuggestions {
            queries: Vec::new(),
            sites: Vec::new(),
        },
    }
}

fn opening(url: &str, is_private: bool) -> mobile_store::TabAction {
    mobile_store::TabAction::Open {
        request: mobile_store::OpenRequest {
            url: url.to_owned(),
            title: None,
            origin: mobile_store::TabOrigin::Typed,
            is_private,
            after: None,
            selecting: true,
            space_id: None,
            received: None,
            pinned_key: None,
        },
    }
}

fn google() -> SearchConfig {
    SearchConfig {
        website_first: true,
        switch_to_open_tab: true,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tab_change_finishes_while_a_ranking_is_still_open() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let tabs = core.tabs();
    tabs.apply(opening("https://first.example/", false), 1)
        .unwrap();
    let omnibox = core.omnibox();
    omnibox
        .suggest("first".to_owned(), typed(8), None)
        .await
        .unwrap();

    let (reached, at_ranking) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    core.inner.omnibox.pause_next_ranking(move || {
        reached.send(()).unwrap();
        released.recv().unwrap();
    });
    let ranking = {
        let omnibox = core.omnibox();
        std::thread::spawn(move || omnibox.suggest_warm("first".to_owned(), typed(8)))
    };
    at_ranking.recv().unwrap();

    let tabs_held = core.inner.store.tabs_are_locked();
    let config_held = core.inner.omnibox.config.is_locked();
    let changed_first = !tabs_held && !config_held && {
        let changing = std::thread::spawn(move || {
            tabs.apply(opening("https://second.example/", false), 2)
                .unwrap();
            omnibox.configure(google()).unwrap();
        });
        changing.join().unwrap();
        !ranking.is_finished()
    };
    release.send(()).unwrap();
    let ranked = ranking.join().unwrap().unwrap();

    assert!(!tabs_held, "a ranking holds the tabs lock");
    assert!(!config_held, "a ranking holds the search settings lock");
    assert!(changed_first);
    assert_ne!(ranked.items, Vec::new());
    assert_eq!(core.tabs().snapshot().open.len(), 2);
    core.close().await.unwrap();
}

fn copied(core: &Core) -> Arc<[RankedTab]> {
    core.inner
        .omnibox
        .ranked_tabs
        .copied_from(&core.inner.store)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typing_shares_one_copy_of_the_tabs_until_they_change() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let tabs = core.tabs();
    tabs.apply(opening("https://first.example/", false), 1)
        .unwrap();
    let first = copied(&core);
    assert!(Arc::ptr_eq(&first, &copied(&core)));

    tabs.apply(opening("https://second.example/", false), 2)
        .unwrap();
    let second = copied(&core);
    assert_eq!(second.len(), 2);

    let private = tabs
        .apply(opening("https://private.example/", true), 3)
        .unwrap()
        .opened
        .unwrap();
    let patch = mobile_store::TabPatch {
        title: Some("Renamed".to_owned()),
        ..mobile_store::TabPatch::default()
    };
    assert!(copied(&core).iter().any(|t| t.url == private.url));
    tabs.apply(
        mobile_store::TabAction::Update {
            id: private.id,
            patch,
        },
        4,
    )
    .unwrap();
    assert!(copied(&core).iter().any(|t| t.title == "Renamed"));
    tabs.apply(mobile_store::TabAction::CloseAllPrivate, 5)
        .unwrap();
    assert_eq!(copied(&core).len(), 2);
    core.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_to_open_tab_setting_controls_default_tab_row() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    assert_eq!(
        core.settings()
            .get(mobile_store::SettingKey::SwitchToOpenTab),
        mobile_store::SettingValue::Bool(true)
    );
    let tab = core
        .tabs()
        .apply(opening("https://example.com/", false), 1)
        .unwrap()
        .opened
        .unwrap();
    let omnibox = core.omnibox();
    omnibox.configure(google()).unwrap();
    let on = omnibox
        .suggest("example.com".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert!(matches!(
        on.items.first(),
        Some(Suggestion::Page { tab_id: Some(id), .. }) if id == &tab.id
    ));

    core.settings()
        .set(
            mobile_store::SettingKey::SwitchToOpenTab,
            mobile_store::SettingValue::Bool(false),
        )
        .unwrap();
    assert_eq!(
        core.settings()
            .get(mobile_store::SettingKey::SwitchToOpenTab),
        mobile_store::SettingValue::Bool(false)
    );
    omnibox
        .configure(SearchConfig {
            switch_to_open_tab: false,
            ..google()
        })
        .unwrap();
    let off = omnibox
        .suggest("example.com".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert!(matches!(
        off.items.first(),
        Some(Suggestion::Page { tab_id: None, .. })
    ));

    let plan_tab = core
        .tabs()
        .apply(opening("https://docs.example/q4", false), 2)
        .unwrap()
        .opened
        .unwrap();
    core.tabs()
        .commit_navigation(mobile_store::navigation::NavigationCommit {
            tab_id: plan_tab.id.clone(),
            navigation_id: 1,
            url: "https://docs.example/q4".to_owned(),
            title: "Quarterly plan".to_owned(),
            favicon_url: None,
            transition: mobile_store::history::Transition::Typed,
            can_go_back: false,
            can_go_forward: false,
            committed_ms: 3,
        })
        .await
        .unwrap();
    omnibox
        .configure(SearchConfig {
            website_first: false,
            switch_to_open_tab: true,
        })
        .unwrap();
    let promoted = omnibox
        .suggest("quarterly".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert!(matches!(
        promoted.items.first(),
        Some(Suggestion::Page { tab_id: Some(id), .. }) if id == &plan_tab.id
    ));
    core.tabs()
        .apply(
            mobile_store::TabAction::Close {
                id: plan_tab.id.clone(),
            },
            4,
        )
        .unwrap();
    let closed = omnibox
        .suggest("quarterly".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert!(matches!(
        closed.items.first(),
        Some(Suggestion::Search { .. })
    ));
    core.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reload_holds_the_engines_before_it_reads_which_one_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let inner = &core.inner;
    std::thread::scope(|scope| {
        let choosing = inner.store.update_setting(SettingKey::SearchEngine, |_| {
            scope.spawn(|| inner.reload_engines());
            let give_up = Instant::now() + std::time::Duration::from_secs(10);
            while inner.omnibox.config.try_read().is_some() {
                assert!(Instant::now() < give_up, "the reload read the choice first");
                std::thread::yield_now();
            }
            Ok((Some(SettingValue::Text("duckduckgo".into())), ()))
        });
        choosing.unwrap();
    });
    assert_eq!(core.omnibox().current_engine().id, "duckduckgo");
    core.close().await.unwrap();
}

fn visit_input(url: &str, title: &str, visited_ms: i64) -> mobile_store::history::VisitInput {
    mobile_store::history::VisitInput {
        url: url.to_owned(),
        title: title.to_owned(),
        transition: mobile_store::history::Transition::Link,
        space_id: None,
        visited_ms,
        is_private: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anchor_and_trailing_slash_visits_complete_after_patch_and_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let history = core.history();
    let omnibox = core.omnibox();
    omnibox.configure(google()).unwrap();

    for i in 0..100i64 {
        history
            .record_visit(visit_input(
                "https://example.com/alpha#overview",
                "Alpha Overview",
                1_000 + i,
            ))
            .await
            .unwrap();
    }
    for i in 0..3i64 {
        history
            .record_visit(visit_input(
                "https://example.com/alpine/team",
                "Alpine Team",
                2_000 + i,
            ))
            .await
            .unwrap();
    }
    refresh_index(&core.inner).unwrap();

    history
        .record_visit(visit_input("https://example.com/alpha", "Alpha", 3_000))
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();

    let after_patch = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(after_patch.completion, "pha", "{:?}", after_patch.items);

    let fresh = build_index(&core.inner).unwrap();
    assert!(core.inner.omnibox.index_is(&fresh));

    core.inner.omnibox.rebuild();
    refresh_index(&core.inner).unwrap();
    let after_rebuild = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(after_rebuild.completion, "pha", "{:?}", after_rebuild.items);

    history
        .delete_urls(
            vec!["https://example.com/alpha".to_owned()],
            crate::core::HistoryScope::Everywhere,
        )
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();

    let after_delete = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    let delete_urls: Vec<&str> = after_delete
        .items
        .iter()
        .filter_map(|item| match item {
            Suggestion::Page { url, .. } => Some(url.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        delete_urls.contains(&"https://example.com/alpha#overview"),
        "{delete_urls:?}"
    );
    assert!(!delete_urls.contains(&"https://example.com/alpha"));
    let fresh_after_delete = build_index(&core.inner).unwrap();
    assert!(core.inner.omnibox.index_is(&fresh_after_delete));

    let summary = history.summary(10, None).await.unwrap();
    let alpha = summary
        .iter()
        .find(|row| row.url == "https://example.com/alpha#overview")
        .unwrap();
    assert_eq!(alpha.visits, 100);

    core.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incremental_index_matches_fresh_build_across_anchor_and_slash_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let history = core.history();
    refresh_index(&core.inner).unwrap();

    let v1 = history
        .record_visit(visit_input("https://docs.example/guide", "Guide", 10))
        .await
        .unwrap()
        .unwrap();
    history
        .record_visit(visit_input("https://docs.example/guide/", "", 20))
        .await
        .unwrap();
    history
        .record_visit(visit_input(
            "https://docs.example/guide#install",
            "Install",
            30,
        ))
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    history
        .amend_visit(
            v1.id,
            Some("https://docs.example/guide/#top".to_owned()),
            Some("Guide Top".to_owned()),
        )
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    history
        .delete_urls(
            vec!["https://docs.example/guide#install".to_owned()],
            crate::core::HistoryScope::Everywhere,
        )
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    history
        .delete_urls(
            vec![
                "https://docs.example/guide/".to_owned(),
                "https://docs.example/guide/#top".to_owned(),
            ],
            crate::core::HistoryScope::Everywhere,
        )
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    core.close().await.unwrap();
}

async fn record_visits(
    history: &crate::core::History,
    url: &str,
    title: &str,
    start_ms: i64,
    count: i64,
) {
    for i in 0..count {
        history
            .record_visit(visit_input(url, title, start_ms + i))
            .await
            .unwrap();
    }
}

fn page_urls_in(result: &SuggestResult) -> Vec<&str> {
    result
        .items
        .iter()
        .filter_map(|item| match item {
            Suggestion::Page { url, .. } => Some(url.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spa_routes_stay_distinct_and_cross_key_amend_matches_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let history = core.history();
    let omnibox = core.omnibox();
    omnibox.configure(google()).unwrap();

    record_visits(
        &history,
        "https://example.com/alpha#/inbox",
        "Alpha Inbox",
        1_000,
        100,
    )
    .await;
    record_visits(
        &history,
        "https://example.com/alpha#!/settings",
        "Alpha Settings",
        2_000,
        50,
    )
    .await;
    record_visits(
        &history,
        "https://example.com/alpine/team",
        "Alpine Team",
        3_000,
        3,
    )
    .await;
    let moved = history
        .record_visit(visit_input(
            "https://example.com/alpha#overview",
            "Alpha Overview",
            4_000,
        ))
        .await
        .unwrap()
        .unwrap();
    refresh_index(&core.inner).unwrap();

    let after_patch = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(after_patch.completion, "pine/", "{:?}", after_patch.items);
    let patched_urls = page_urls_in(&after_patch);
    for url in [
        "https://example.com/alpha#overview",
        "https://example.com/alpha#/inbox",
        "https://example.com/alpha#!/settings",
    ] {
        assert!(patched_urls.contains(&url), "{patched_urls:?}");
    }
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    history
        .amend_visit(
            moved.id,
            Some("https://example.com/beta".to_owned()),
            Some("Beta".to_owned()),
        )
        .await
        .unwrap();
    refresh_index(&core.inner).unwrap();
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );
    let summary = history.summary(10, None).await.unwrap();
    let visits_of = |url: &str| {
        summary
            .iter()
            .find(|row| row.url == url)
            .map(|row| row.visits)
    };
    assert_eq!(visits_of("https://example.com/alpha#overview"), None);
    assert_eq!(visits_of("https://example.com/alpha#/inbox"), Some(100));
    assert_eq!(visits_of("https://example.com/alpha#!/settings"), Some(50));
    assert_eq!(visits_of("https://example.com/beta"), Some(1));

    core.inner.omnibox.rebuild();
    refresh_index(&core.inner).unwrap();
    let after_rebuild = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(
        after_rebuild.completion, "pine/",
        "{:?}",
        after_rebuild.items
    );
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    core.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anchor_newest_still_completes_plain_url_while_summary_keeps_exact_variants() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let history = core.history();
    let omnibox = core.omnibox();
    omnibox.configure(google()).unwrap();

    record_visits(&history, "https://example.com/alpha", "Alpha", 1_000, 100).await;
    record_visits(
        &history,
        "https://example.com/alpine/team",
        "Alpine Team",
        2_000,
        3,
    )
    .await;
    refresh_index(&core.inner).unwrap();

    record_visits(
        &history,
        "https://example.com/alpha#overview",
        "Alpha Overview",
        3_000,
        1,
    )
    .await;
    refresh_index(&core.inner).unwrap();

    let after_patch = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(after_patch.completion, "pha", "{:?}", after_patch.items);
    assert_eq!(
        page_urls_in(&after_patch).first().copied(),
        Some("https://example.com/alpha")
    );
    assert!(
        core.inner
            .omnibox
            .index_is(&build_index(&core.inner).unwrap())
    );

    core.inner.omnibox.rebuild();
    refresh_index(&core.inner).unwrap();
    let after_rebuild = omnibox
        .suggest("example.com/al".to_owned(), typed(8), None)
        .await
        .unwrap();
    assert_eq!(after_rebuild.completion, "pha", "{:?}", after_rebuild.items);
    assert_eq!(
        page_urls_in(&after_rebuild).first().copied(),
        Some("https://example.com/alpha")
    );

    let one = "https://www.google.com/search?q=secret#one";
    let two = "https://www.google.com/search?q=secret#two";
    record_visits(&history, one, "secret", 4_000, 1).await;
    record_visits(&history, two, "secret", 5_000, 1).await;
    let listed = history.summary(20, None).await.unwrap();
    let secret_urls: Vec<String> = listed
        .into_iter()
        .filter(|row| row.url.contains("q=secret"))
        .map(|row| row.url)
        .collect();
    assert_eq!(secret_urls, vec![two.to_owned(), one.to_owned()]);
    history
        .delete_urls(secret_urls, crate::core::HistoryScope::Everywhere)
        .await
        .unwrap();
    let remaining = history.summary(20, None).await.unwrap();
    assert!(!remaining.iter().any(|row| row.url.contains("q=secret")));

    core.close().await.unwrap();
}
