use super::services::{HISTORY_BATCH, saved_origin};
use super::*;
use crate::import_readers::fixture;

pub(crate) fn coordinator(setup: impl FnOnce(&engine::MockBrowserEngine)) -> Arc<AppCoordinator> {
    coordinator_and_engine(setup).0
}

pub(crate) fn coordinator_and_engine(
    setup: impl FnOnce(&engine::MockBrowserEngine),
) -> (Arc<AppCoordinator>, Arc<engine::MockBrowserEngine>) {
    let store = Arc::new(crate::test_fixtures::fresh_store(
        state::ids::IdGen::with_launch("cases"),
    ));
    let mock = Arc::new(engine::MockBrowserEngine::started());
    setup(&mock);
    let engine: Arc<dyn engine::BrowserEngine> = mock.clone();
    let app = AppCoordinator::new(store, engine, crate::CoordinatorConfig::default());
    app.start();
    app.pump();
    (app, mock)
}

pub(crate) fn plan_for(source: &str, path: &str, kinds: &[&str]) -> ImportPlan {
    ImportPlan {
        source_id: source.into(),
        source_name: source.into(),
        profiles: vec![ImportBrowserProfile {
            id: "Default".into(),
            name: "Person".into(),
            path: fixture(path).display().to_string(),
            is_default: true,
            ..Default::default()
        }],
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
        ..Default::default()
    }
}

pub(crate) fn chrome(kinds: &[&str]) -> ImportPlan {
    plan_for(
        "chrome",
        "home/Library/Application Support/Google/Chrome/Default",
        kinds,
    )
}

pub(super) fn begin(app: &AppCoordinator, plan: &ImportPlan) -> u64 {
    app.begin_import(
        &plan.source_name,
        stages_for(&ImportRequest {
            source: plan.source_id.clone(),
            data: plan.kinds.clone(),
        }),
    )
}

pub(crate) fn apply(app: &AppCoordinator, plan: ImportPlan, read: Vec<ReadProfile>) {
    let _serial = crate::telemetry::test_client::serial();
    apply_counted(app, plan, read, None);
}

pub(crate) fn apply_counted(
    app: &AppCoordinator,
    plan: ImportPlan,
    read: Vec<ReadProfile>,
    consent: Option<telemetry::Consent>,
) {
    let run = begin(app, &plan);
    let cancel = Arc::new(AtomicBool::new(false));
    app.apply_import(run, &cancel, plan, Ok(read), consent);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.import_progress().is_some_and(|p| p.finished) {
        assert!(std::time::Instant::now() < deadline, "the import finishes");
        app.pump();
        app.poll_parked();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(super) fn settle(app: &AppCoordinator) {
    for _ in 0..80 {
        app.pump();
        app.poll_parked();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(crate) fn stage(app: &AppCoordinator, key: &str) -> ui::host_data::ImportStage {
    app.import_progress().unwrap().stage(key).cloned().unwrap()
}

pub(super) fn history_rows(rows: usize) -> ReadProfile {
    ReadProfile {
        history: Some(Ok((0..rows)
            .map(|n| HistoryEntry {
                url: format!("https://h{n}.example/"),
                title: String::new(),
                visits: 1,
                last_visit_ms: 1.0,
            })
            .collect())),
        ..ReadProfile::default()
    }
}

#[test]
fn a_login_saves_only_under_a_plain_web_origin() {
    let login = |realm: &str| Credential {
        url: "https://form.example/".into(),
        username: "alex".into(),
        password: zeroize::Zeroizing::new("pw".into()),
        realm: Some(realm.into()),
    };
    assert_eq!(saved_origin(&login("https://alex@bank.example/")), None);
    assert_eq!(saved_origin(&login("https://alex:pw@bank.example/")), None);
    assert_eq!(
        saved_origin(&login("https://Bank.Example:443/login")).as_deref(),
        Some("https://bank.example")
    );
    assert_eq!(
        saved_origin(&login("http://a.example:8080/x")).as_deref(),
        Some("http://a.example:8080")
    );
    let android = Credential {
        url: "android://hash@com.example.app/".into(),
        realm: None,
        ..login("unused")
    };
    assert_eq!(
        saved_origin(&android).as_deref(),
        Some("android://hash@com.example.app")
    );
}

#[test]
fn cancelling_stops_the_passwords_still_to_save() {
    use std::sync::atomic::AtomicUsize;
    let cancel = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let (stop, counted) = (Arc::clone(&cancel), Arc::clone(&calls));
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            stop.store(true, Ordering::Release);
            Ok(json!({ "ok": true }))
        });
    });
    let credentials = (0..3)
        .map(|n| Credential {
            url: format!("https://site{n}.example/"),
            username: "alex".into(),
            password: zeroize::Zeroizing::new("pw".into()),
            realm: None,
        })
        .collect();
    let plan = chrome(&["passwords"]);
    let run = begin(&app, &plan);
    app.apply_import(
        run,
        &cancel,
        plan,
        Ok(vec![ReadProfile {
            passwords: Some(Ok(credentials)),
            ..ReadProfile::default()
        }]),
        None,
    );
    settle(&app);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn firefox_passwords_are_saved_under_the_page_that_kept_them() {
    let origins = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let seen = Arc::clone(&origins);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |_, args| {
            seen.lock()
                .push(args["origin"].as_str().unwrap_or_default().to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let credential = |url: &str, realm: Option<&str>, password: &str| Credential {
        url: url.into(),
        username: "alex".into(),
        password: zeroize::Zeroizing::new(password.into()),
        realm: realm.map(str::to_owned),
    };
    let read = vec![ReadProfile {
        passwords: Some(Ok(vec![
            credential(
                "https://submit.example/login",
                Some("https://saved.example"),
                "pw",
            ),
            credential("https://basic.example/", Some("Secure Area"), "pw"),
            credential("https://empty.example/", None, ""),
        ])),
        ..ReadProfile::default()
    }];
    apply(&app, chrome(&["passwords"]), read);
    assert_eq!(
        *origins.lock(),
        vec![
            "https://saved.example".to_owned(),
            "https://basic.example".to_owned()
        ]
    );
    assert_eq!(stage(&app, "passwords").done, 2);
}

#[test]
fn a_new_destination_profile_gets_its_history_and_bookmarks() {
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_history_import", |_, _| Ok(json!({ "ok": true })));
        engine.set_service_handler("ac_bookmarks_apply", |_, _| Ok(json!({ "skipped": 0 })));
    });
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks.html");
    std::fs::write(
        &file,
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p><DT><A HREF=\"https://second.example/\">S</A></DL><p>",
    )
    .unwrap();
    let tree = read_source(&ImportSource::BookmarksFile { path: file }).unwrap();
    let mut second = history_rows(2);
    second.name = "Second".into();
    second.bookmarks = Some(Ok(tree));
    apply(
        &app,
        chrome(&["bookmarks", "history"]),
        vec![history_rows(1), second],
    );
    let history = stage(&app, "history");
    assert_eq!((history.done, history.state), (3, StageState::Done));
    assert_eq!(stage(&app, "bookmarks").done, 1);
    settle(&app);
    let state = app.store().snapshot();
    let made = state
        .profile_order
        .iter()
        .find(|id| {
            state
                .profile(id.as_str())
                .is_some_and(|p| p.name == "Second")
        })
        .cloned()
        .expect("the second profile was made");
    let tree = state
        .bookmarks
        .get(&state.engine_profile(&made))
        .expect("its bookmarks");
    assert!(tree.find_url("https://second.example/").is_some());
}

#[test]
fn cancelling_stops_the_history_batches_still_to_send() {
    use std::sync::atomic::AtomicUsize;
    let cancel = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let (stop, counted) = (Arc::clone(&cancel), Arc::clone(&calls));
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_history_import", move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            stop.store(true, Ordering::Release);
            Ok(json!({ "ok": true }))
        });
    });
    let plan = chrome(&["history"]);
    let run = begin(&app, &plan);
    app.apply_import(
        run,
        &cancel,
        plan,
        Ok(vec![history_rows(HISTORY_BATCH * 3)]),
        None,
    );
    settle(&app);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn history_counts_only_rows_the_engine_keeps_and_a_failed_batch_shows() {
    use std::sync::atomic::AtomicUsize;
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_history_import", |_, _| Ok(json!({ "ok": true })));
    });
    let mut read = history_rows(2);
    if let Some(Ok(rows)) = read.history.as_mut() {
        rows.push(HistoryEntry {
            url: "file:///Users/x/notes.txt".into(),
            title: String::new(),
            visits: 1,
            last_visit_ms: 1.0,
        });
        rows.push(HistoryEntry {
            url: "https://never.example/".into(),
            title: String::new(),
            visits: 1,
            last_visit_ms: 0.0,
        });
    }
    apply(&app, chrome(&["history"]), vec![read]);
    assert_eq!(stage(&app, "history").done, 2);

    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_history_import", move |_, _| {
            if counted.fetch_add(1, Ordering::SeqCst) == 1 {
                Err(engine::EngineError::Failed("disk full".into()))
            } else {
                Ok(json!({ "ok": true }))
            }
        });
    });
    apply(
        &app,
        chrome(&["history"]),
        vec![history_rows(HISTORY_BATCH + 1)],
    );
    let history = stage(&app, "history");
    assert_eq!(history.done, HISTORY_BATCH);
    assert!(matches!(history.state, StageState::Failed(_)));
}

#[test]
fn pinned_tabs_that_failed_never_borrow_the_count_of_the_open_tabs() {
    let app = coordinator(|_| {});
    let read = ReadProfile {
        tabs: Some(Ok(vec![ImportedTab {
            url: "https://open.example/".into(),
            ..Default::default()
        }])),
        refused: vec!["pinnedTabs"],
        ..ReadProfile::default()
    };
    apply(&app, chrome(&["tabs", "pinnedTabs"]), vec![read]);
    assert_eq!(stage(&app, "tabs").done, 1);
    let pinned = stage(&app, "pinnedTabs");
    assert!(matches!(pinned.state, StageState::Failed(_)));
    assert_eq!(pinned.done, 0);
}

fn dia_sidebar_read(kinds: &[&str]) -> ReadProfile {
    let tab = |url: &str| ImportedTab {
        url: url.into(),
        ..ImportedTab::default()
    };
    let mut space = SpaceSuggestion {
        id: "home".into(),
        ..SpaceSuggestion::default()
    };
    if kinds.contains(&"tabs") {
        space.tabs = vec![tab("https://open.example/")];
    }
    if kinds.contains(&"pinnedTabs") {
        space.pinned = vec![
            link("https://row-a.example/"),
            link("https://row-b.example/"),
            PinNode {
                title: "Folder".into(),
                children: vec![link("https://nested.example/")],
                ..PinNode::default()
            },
        ];
    }
    if kinds.contains(&"favorites") {
        space.favorites = vec![tab("https://fav-a.example/"), tab("https://fav-b.example/")];
    }
    ReadProfile {
        name: "Home".into(),
        dia_spaces: Some((vec![space], None)),
        ..ReadProfile::default()
    }
}

#[test]
fn every_kind_of_tab_keeps_its_own_count_when_a_second_dia_profile_is_refused() {
    let counts = [("tabs", 1), ("pinnedTabs", 3), ("favorites", 2)];
    let choices: [&'static [&'static str]; 6] = [
        &["pinnedTabs"],
        &["favorites"],
        &["tabs"],
        &["tabs", "pinnedTabs"],
        &["pinnedTabs", "favorites"],
        &["tabs", "pinnedTabs", "favorites"],
    ];
    for kinds in choices {
        for refused in [true, false] {
            let mut read = vec![dia_sidebar_read(kinds)];
            if refused {
                read.push(ReadProfile {
                    name: "Work".into(),
                    refused: kinds.to_vec(),
                    ..ReadProfile::default()
                });
            }
            let app = coordinator(|_| {});
            apply(&app, plan_for("dia", "home", kinds), read);
            for (kind, count) in counts.into_iter().filter(|(kind, _)| kinds.contains(kind)) {
                let stage = stage(&app, kind);
                assert_eq!(stage.done, count, "{kind} of {kinds:?}");
                assert_eq!(matches!(stage.state, StageState::Failed(_)), refused);
            }
            let progress = app.import_progress().unwrap();
            let shown = [
                ("tabs", "1 tab"),
                ("pinnedTabs", "3 pinned tabs"),
                ("favorites", "2 favorites"),
            ]
            .into_iter()
            .filter(|(kind, _)| !refused && kinds.contains(kind))
            .map(|(_, line)| line)
            .collect::<Vec<_>>();
            assert_eq!(ui::import::summary(&progress), shown, "{kinds:?}");
        }
    }
}

#[test]
fn pinned_tabs_that_arrived_are_not_credited_to_the_open_tabs_that_failed() {
    let app = coordinator(|_| {});
    let mut read = dia_sidebar_read(&["pinnedTabs"]);
    read.refused = vec!["tabs"];
    apply(
        &app,
        plan_for("dia", "home", &["tabs", "pinnedTabs"]),
        vec![read],
    );
    assert_eq!(stage(&app, "tabs").done, 0);
    let pinned = stage(&app, "pinnedTabs");
    assert_eq!((pinned.done, pinned.state), (3, StageState::Done));
    let progress = app.import_progress().unwrap();
    assert_eq!(ui::import::summary(&progress), ["3 pinned tabs"]);
}

#[test]
fn a_refused_batch_of_tabs_fails_only_the_kind_it_held() {
    let kinds = ["tabs", "pinnedTabs"];
    let run = |app: &AppCoordinator, kinds: &[&str]| {
        apply(
            app,
            plan_for("dia", "home", kinds),
            vec![dia_sidebar_read(kinds)],
        );
    };
    for (already, lost, kept) in [
        (None, "pinnedTabs", "tabs"),
        (Some("pinnedTabs"), "tabs", "pinnedTabs"),
    ] {
        let app = coordinator(|_| {});
        if let Some(kind) = already {
            run(&app, &[kind]);
        }
        app.bridge.lock().import_batches_refused = 1;
        run(&app, &kinds);
        assert_eq!(app.bridge.lock().import_batches_refused, 0);
        let state = stage(&app, lost).state;
        assert!(matches!(state, StageState::Failed(_)), "{lost}: {state:?}");
        assert_eq!(stage(&app, kept).state, StageState::Done, "{kept}");
    }
}

#[test]
fn spaces_without_tabs_count_as_brought_over_when_the_rest_failed() {
    let space = |id: &str| SpaceSuggestion {
        id: id.into(),
        name: id.into(),
        ..SpaceSuggestion::default()
    };
    let app = coordinator(|_| {});
    let read = ReadProfile {
        name: "Default".into(),
        spaces: Some(Ok(vec![space("Reading"), space("Travel")])),
        history: Some(Err("damaged".into())),
        ..ReadProfile::default()
    };
    apply(
        &app,
        plan_for("arc", "home", &["spaces", "history"]),
        vec![read],
    );
    assert!(matches!(
        stage(&app, "history").state,
        StageState::Failed(_)
    ));
    let names = |name: &str| {
        let state = app.store().snapshot();
        state.profiles.values().any(|p| p.name == name)
    };
    assert!(names("Reading") && names("Travel"));
    assert_eq!(stage(&app, "spaces").done, 2);
}

#[test]
fn pins_from_a_browser_without_a_pinned_choice_count_as_its_tabs() {
    for grouped in [false, true] {
        let app = coordinator(|_| {});
        let tab = |url: &str, pinned: bool| ImportedTab {
            url: url.into(),
            pinned,
            ..ImportedTab::default()
        };
        let read = ReadProfile {
            tabs: Some(Ok(vec![
                tab("https://pin.example/", true),
                tab("https://open.example/", false),
            ])),
            tab_groups: grouped
                .then(ImportedTabGroup::default)
                .into_iter()
                .collect(),
            ..ReadProfile::default()
        };
        apply(&app, chrome(&["tabs"]), vec![read]);
        assert_eq!(stage(&app, "tabs").done, 2, "grouped: {grouped}");
    }
}

#[test]
fn history_counts_each_new_page_once_and_skips_pages_already_in_history() {
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_history_import", |_, _| Ok(json!({ "ok": true })));
    });
    let target = app.store().snapshot().last_active_profile();
    let _ = app.dispatch_quietly(state::Action::ReplaceHistory {
        profile: target,
        entries: vec![state::history::HistoryEntry {
            url: "https://h0.example/".into(),
            title: String::new(),
            favicon: None,
            visits: 1,
            last_visit: 1,
            visit_times: Vec::new(),
            earlier_visit: None,
        }],
    });
    let mut read = history_rows(3);
    if let Some(Ok(rows)) = read.history.as_mut() {
        let again = rows[1].clone();
        rows.push(again);
    }
    apply(&app, chrome(&["history"]), vec![read]);
    assert_eq!(stage(&app, "history").done, 2);
}

#[test]
fn a_split_keeps_every_pane_when_one_page_is_already_pinned() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let pinned = IncomingTab {
        url: "https://mail.example/".into(),
        title: "Mail".into(),
        custom_title: None,
        pin: Some(state::model::TabPin::Row),
        split_id: None,
    };
    assert_eq!(
        app.import_tab_list(&profile, &[pinned], None, false).len(),
        1
    );
    let link = |url: &str| PinNode {
        title: url.into(),
        url: Some(url.into()),
        ..PinNode::default()
    };
    let space = SpaceSuggestion {
        id: "s".into(),
        name: "S".into(),
        pinned: vec![PinNode {
            role: Some(crate::import_readers::SPLIT_ROLE.into()),
            children: vec![
                link("https://docs.example/a"),
                link("https://mail.example/"),
            ],
            ..PinNode::default()
        }],
        ..SpaceSuggestion::default()
    };
    app.import_space(&profile, &space);
    let state = app.store().snapshot();
    let split_urls: Vec<Vec<String>> = state
        .splits
        .values()
        .map(|split| {
            split
                .tab_ids()
                .iter()
                .filter_map(|id| state.tab(id.as_str()).map(|t| t.url.clone()))
                .collect()
        })
        .collect();
    assert!(
        split_urls.contains(&vec![
            "https://docs.example/a".to_owned(),
            "https://mail.example/".to_owned()
        ]),
        "{split_urls:?}"
    );
    app.import_space(&profile, &space);
    assert_eq!(app.store().snapshot().splits.len(), split_urls.len());
}

#[test]
fn a_deselected_dia_profile_is_never_taken_for_a_folderless_one() {
    use crate::import_readers::dia_tabs;
    let windows: Vec<dia_tabs::ScriptWindow> =
        serde_json::from_slice(&std::fs::read(fixture("dia/applescript-windows.json")).unwrap())
            .unwrap();
    let result = dia_tabs::build(&windows);
    let mut plan = plan_for(
        "dia",
        "home/Library/Application Support/Dia/User Data/Profile 2",
        &["tabs", "pinnedTabs"],
    );
    plan.profiles[0].id = "Profile 2".into();
    plan.profiles[0].name = "Work".into();
    let read = read_plan_reading(&plan, None, &AtomicBool::new(false), None, true, &|| {
        Some(Ok(result.clone()))
    })
    .unwrap();
    assert_eq!(
        read.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        vec!["Work"]
    );
}

#[test]
fn a_deselected_dia_profile_stays_out_when_a_chosen_one_has_vanished() {
    use crate::import_readers::dia_tabs;
    let windows: Vec<dia_tabs::ScriptWindow> =
        serde_json::from_slice(&std::fs::read(fixture("dia/applescript-windows.json")).unwrap())
            .unwrap();
    let result = dia_tabs::build(&windows);
    let mut plan = plan_for(
        "dia",
        "home/Library/Application Support/Dia/User Data/Profile 2",
        &["tabs", "pinnedTabs"],
    );
    plan.profiles[0].id = "Profile 2".into();
    plan.profiles[0].name = "Work".into();
    let mut gone = plan.profiles[0].clone();
    gone.id = "Profile 9".into();
    gone.name = "Gone".into();
    gone.path = fixture("home/Library/Application Support/Dia/User Data/Profile 9")
        .display()
        .to_string();
    gone.is_default = false;
    plan.profiles.push(gone);
    let read = read_plan_reading(&plan, None, &AtomicBool::new(false), None, true, &|| {
        Some(Ok(result.clone()))
    })
    .unwrap();
    assert!(
        read.iter().all(|r| r.name != "Personal"),
        "{:?}",
        read.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()
    );
}

fn engine_read(engine: ImportedSearchEngine) -> Vec<ReadProfile> {
    vec![ReadProfile {
        default_profile: true,
        search_engine: Some(engine),
        ..ReadProfile::default()
    }]
}

fn duckduckgo() -> ImportedSearchEngine {
    ImportedSearchEngine {
        name: "DuckDuckGo".into(),
        keyword: "duckduckgo.com".into(),
        url: "https://duckduckgo.com/?q={searchTerms}".into(),
        prepopulate_id: Some(92),
    }
}

fn choose_engine(app: &AppCoordinator, id: &str) {
    app.dispatch_quietly(state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new().set("searchEngine", id),
        from_sync: false,
    });
}

#[test]
fn a_cancelled_import_leaves_the_search_engine_alone() {
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&cancel);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_history_import", move |_, _| {
            stop.store(true, Ordering::Release);
            Ok(json!({ "ok": true }))
        });
    });
    let before = app.store().snapshot().settings.search_engine.clone();
    let mut read = engine_read(duckduckgo());
    read[0].history = history_rows(1).history;
    let plan = chrome(&["history"]);
    let run = begin(&app, &plan);
    app.apply_import(run, &cancel, plan, Ok(read), None);
    settle(&app);
    assert_ne!(before, "duckduckgo");
    assert_eq!(app.store().snapshot().settings.search_engine, before);
}

#[test]
fn first_setup_brings_the_search_engine_over_even_after_a_choice() {
    let app = coordinator(|_| {});
    choose_engine(&app, "kagi");
    let mut plan = chrome(&["extensions"]);
    plan.first_setup = true;
    apply(&app, plan, engine_read(duckduckgo()));
    assert_eq!(app.store().snapshot().settings.search_engine, "duckduckgo");
    assert!(
        !app.import_progress()
            .unwrap()
            .search_engine
            .unwrap()
            .offered
    );
}

#[test]
fn first_setup_switches_to_an_engine_whose_shortcut_a_site_search_uses() {
    let app = coordinator(|_| {});
    let settings = app.store().snapshot().settings.clone();
    let patch = ui::settings::subpages::site_search_patch_for(
        &settings,
        None,
        "Foo",
        "www.foo.example",
        "https://www.foo.example/search?q=%s",
        "",
    )
    .unwrap();
    app.dispatch_quietly(state::Action::UpdateSettings {
        patch,
        from_sync: false,
    });
    let foo = ImportedSearchEngine {
        name: "Foo".into(),
        keyword: "foo.example".into(),
        url: "https://foo.example/?q={searchTerms}".into(),
        prepopulate_id: None,
    };
    let mut plan = chrome(&["extensions"]);
    plan.first_setup = true;
    apply(&app, plan, engine_read(foo));
    let settings = app.store().snapshot().settings.clone();
    let chosen = settings
        .custom_search_engines
        .iter()
        .find(|e| e.id == settings.search_engine)
        .unwrap();
    assert_eq!(chosen.keyword, "foo.example-2");
    assert_eq!(chosen.url, "https://foo.example/?q=%s");
}

#[test]
fn an_imported_engine_with_an_occupied_keyword_and_host_still_gets_an_offer() {
    let app = coordinator(|_| {});
    let patch = ui::settings::subpages::engine_patch_for(
        &app.store().snapshot().settings,
        None,
        "Original",
        "foo.example",
        "https://foo.example/old?q=%s",
    )
    .unwrap();
    app.dispatch_quietly(state::Action::UpdateSettings {
        patch,
        from_sync: false,
    });
    choose_engine(&app, "kagi");
    let imported = ImportedSearchEngine {
        name: "New".into(),
        keyword: "foo.example".into(),
        url: "https://foo.example/new?q={searchTerms}".into(),
        prepopulate_id: None,
    };
    apply(&app, chrome(&["extensions"]), engine_read(imported));
    let notice = app.import_progress().unwrap().search_engine.unwrap();
    assert!(notice.offered);
    let settings = app.store().snapshot().settings.clone();
    assert_eq!(settings.search_engine, "kagi");
    let offer = ui::import::offered_engine(&settings, &notice.choice).unwrap();
    assert!(offer.renamed);
    let patch = offer.added.unwrap();
    assert_eq!(
        patch.get("customSearchEngines").unwrap()[1]["keyword"],
        "foo.example-2"
    );
}

#[test]
fn an_offer_for_your_own_engine_keeps_its_address_in_case_it_is_deleted() {
    use ui::host_data::EngineChoice;
    let app = coordinator(|_| {});
    let settings = app.store().snapshot().settings.clone();
    let patch = ui::settings::subpages::engine_patch_for(
        &settings,
        None,
        "Mine",
        "mine",
        "https://search.mine.example/?q=%s",
    )
    .unwrap();
    app.dispatch_quietly(state::Action::UpdateSettings {
        patch,
        from_sync: false,
    });
    choose_engine(&app, "kagi");
    let mine = ImportedSearchEngine {
        name: "Mine".into(),
        keyword: "mine".into(),
        url: "https://search.mine.example/?q={searchTerms}".into(),
        prepopulate_id: None,
    };
    apply(&app, chrome(&["extensions"]), engine_read(mine));
    let notice = app.import_progress().unwrap().search_engine.unwrap();
    assert!(notice.offered);
    assert_eq!(
        notice.choice,
        EngineChoice::Custom {
            name: "Mine".into(),
            keyword: "mine".into(),
            url: "https://search.mine.example/?q=%s".into(),
        }
    );
}

#[test]
fn reimporting_arcs_archive_with_fractional_times_adds_nothing_new() {
    use crate::import_readers::arc_extras::{Archive, ArchivedTab};
    let app = coordinator(|_| {});
    let archive = Archive {
        tabs: vec![ArchivedTab {
            url: "https://archived.example/".into(),
            title: "Old".into(),
            custom_title: None,
            archived_at: state::store::now_ms() as f64 - 1000.75,
            space_id: None,
            space_name: None,
            auto: true,
        }],
        ..Archive::default()
    };
    let target = app.store().snapshot().last_active_profile();
    let named = |_: &str| None;
    let spaces = std::collections::HashMap::new();
    let homes = crate::import_apply::ArcHomes {
        spaces: &spaces,
        named: &named,
        fallback: target,
        picked: None,
    };
    assert_eq!(app.import_arc_archive(&archive, &homes).tabs, 1);
    let again = app.import_arc_archive(&archive, &homes);
    assert_eq!((again.tabs, again.already), (0, 1));
    assert_eq!(app.store().snapshot().closed.cleaned_tabs.len(), 1);
}

#[test]
fn extension_profile_pages_count_each_open_and_the_ones_sent_to_another_window() {
    let app = coordinator(|_| {});
    let _client = crate::telemetry::test_client::start(true);
    let on = telemetry::consent_now();
    let default = app.store().snapshot().last_active_profile();
    let work = app
        .dispatch_action(state::Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .expect("a profile")
        .profile
        .expect("a profile id");
    let work_window = app
        .dispatch_action(state::Action::OpenWindow {
            kind: state::windows::WindowKind::Main,
            profile: Some(work.clone()),
            url: None,
            frame: None,
        })
        .expect("a window")
        .window
        .expect("a window id");
    app.pump();
    assert_eq!(
        app.store().snapshot().focus_order.first(),
        Some(&work_window)
    );
    let _ = telemetry::counts::take(on.as_ref());
    let field = |fields: &serde_json::Map<String, Value>, name: &str| {
        fields.get(name).and_then(Value::as_u64).unwrap_or(0)
    };
    let store = ["https://chromewebstore.google.com/detail/abc".to_owned()];
    app.open_in_extension_profile(&work, &store);
    let fields = telemetry::counts::take(on.as_ref());
    assert_eq!(field(&fields, "extension_profile_page_opens"), 1);
    assert_eq!(field(&fields, "extension_profile_page_reroutes"), 0);
    app.open_in_extension_profile(&default, &store);
    let fields = telemetry::counts::take(on.as_ref());
    assert_eq!(field(&fields, "extension_profile_page_opens"), 1);
    assert_eq!(field(&fields, "extension_profile_page_reroutes"), 1);
    app.open_store_pages(&default, &store);
    let fields = telemetry::counts::take(on.as_ref());
    assert_eq!(field(&fields, "extension_profile_page_opens"), 0);
}

#[test]
fn arc_full_multi_space_import_reuses_single_main_window_and_skips_private_or_small_windows() {
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_history_import", |_, _| Ok(json!({ "ok": true })));
        engine.set_service_handler("ac_bookmarks_apply", |_, _| Ok(json!({ "skipped": 0 })));
    });
    let main_window = app.store().snapshot().window_order[0].clone();
    let _incognito = app
        .dispatch_action(state::Action::OpenWindow {
            kind: state::windows::WindowKind::Incognito,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("incognito window")
        .window
        .expect("incognito id");
    let _little = app
        .dispatch_action(state::Action::OpenWindow {
            kind: state::windows::WindowKind::LittleArdia,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("little window")
        .window
        .expect("little id");
    app.pump();
    let windows_before = app.store().snapshot().window_order.len();
    let make_space = |i: usize, profile_id: &str| SpaceSuggestion {
        id: format!("S-{i}"),
        name: format!("Space {i}"),
        profile_id: profile_id.into(),
        pinned: vec![
            PinNode {
                title: format!("Pin {i}"),
                url: Some(format!("https://pin-{i}.example/")),
                ..PinNode::default()
            },
            PinNode {
                title: format!("Folder {i}"),
                children: vec![PinNode {
                    title: format!("Nested {i}"),
                    url: Some(format!("https://nested-{i}.example/")),
                    ..PinNode::default()
                }],
                ..PinNode::default()
            },
        ],
        tabs: vec![ImportedTab {
            url: format!("https://today-{i}.example/"),
            title: format!("Today {i}"),
            ..ImportedTab::default()
        }],
        ..SpaceSuggestion::default()
    };
    let read = vec![
        ReadProfile {
            name: "Default".into(),
            spaces: Some(Ok(vec![
                make_space(0, "Default"),
                make_space(1, "Default"),
                make_space(2, "Default"),
            ])),
            favorites: Some(Ok(vec![ImportedTab {
                url: "https://fav-default.example/".into(),
                title: "Fav".into(),
                pinned: true,
                ..ImportedTab::default()
            }])),
            history: Some(Ok(vec![
                HistoryEntry {
                    url: "https://h1.example/".into(),
                    title: "H1".into(),
                    visits: 1,
                    last_visit_ms: 1_700_000_000_000.0,
                },
                HistoryEntry {
                    url: "https://inf.example/".into(),
                    title: "Inf".into(),
                    visits: 1,
                    last_visit_ms: f64::INFINITY,
                },
            ])),
            ..ReadProfile::default()
        },
        ReadProfile {
            name: "Work Profile".into(),
            spaces: Some(Ok(vec![
                make_space(3, "Profile 1"),
                make_space(4, "Profile 1"),
                make_space(5, "Profile 1"),
            ])),
            favorites: Some(Ok(vec![ImportedTab {
                url: "https://fav-work.example/".into(),
                title: "Fav Work".into(),
                pinned: true,
                ..ImportedTab::default()
            }])),
            ..ReadProfile::default()
        },
    ];
    let plan = ImportPlan {
        source_id: "arc".into(),
        source_name: "Arc".into(),
        kinds: vec![
            "tabs".into(),
            "spaces".into(),
            "pinnedTabs".into(),
            "favorites".into(),
            "history".into(),
        ],
        ..Default::default()
    };
    apply(&app, plan, read);
    let state = app.store().snapshot();
    assert_eq!(state.window_order.len(), windows_before);
    assert_eq!(state.profile_order.len(), 6);
    assert_eq!(stage(&app, "history").done, 1);
    let imported_tabs: Vec<_> = state
        .tabs
        .values()
        .filter(|t| t.url.ends_with(".example/"))
        .collect();
    assert_eq!(imported_tabs.len(), 20);
    assert!(
        imported_tabs
            .iter()
            .all(|t| t.window_id == main_window && !t.profile_id.is_incognito())
    );
}

#[test]
fn open_folder_tree_dedupes_against_open_tabs_instead_of_pinned_tabs() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let pinned = IncomingTab {
        url: "https://shared.example/".into(),
        title: "Shared".into(),
        custom_title: None,
        pin: Some(state::model::TabPin::Row),
        split_id: None,
    };
    assert_eq!(
        app.import_tab_list(&profile, &[pinned], None, false).len(),
        1
    );
    let open = IncomingTab {
        url: "https://open.example/".into(),
        title: "Open".into(),
        custom_title: None,
        pin: None,
        split_id: None,
    };
    assert_eq!(app.import_tab_list(&profile, &[open], None, false).len(), 1);
    let folder = PinNode {
        title: "Open Group".into(),
        children: vec![
            PinNode {
                title: "Shared".into(),
                url: Some("https://shared.example/".into()),
                ..PinNode::default()
            },
            PinNode {
                title: "Open".into(),
                url: Some("https://open.example/".into()),
                ..PinNode::default()
            },
        ],
        ..PinNode::default()
    };
    let mut skipped = 0;
    let (tabs, groups) = app.import_folder_tree(&profile, &folder, false, &mut skipped);
    assert_eq!((tabs, groups, skipped), (1, 1, 0));
    let state = app.store().snapshot();
    let group = state
        .groups
        .values()
        .find(|g| g.name == "Open Group")
        .expect("open group created");
    assert!(!group.pinned);
    assert_eq!(group.tab_ids.len(), 1);
    assert_eq!(
        state.tab(group.tab_ids[0].as_str()).unwrap().url,
        "https://shared.example/"
    );
}

#[test]
fn store_pages_open_in_requested_profile_within_single_main_window() {
    let app = coordinator(|_| {});
    let work = app
        .dispatch_action(state::Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .expect("work profile")
        .profile
        .expect("work id");
    let url =
        "https://chromewebstore.google.com/detail/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned();
    app.open_store_pages(&work, std::slice::from_ref(&url));
    let state = app.store().snapshot();
    assert_eq!(state.window_order.len(), 1);
    let opened = state
        .tabs
        .values()
        .find(|t| t.url == url)
        .expect("store page opened");
    assert_eq!(opened.profile_id, work);
}

#[test]
fn pinned_folder_dedupes_same_url_across_nested_folders() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let folder = PinNode {
        title: "Outer".into(),
        children: vec![
            PinNode {
                title: "Same".into(),
                url: Some("https://dup.example/".into()),
                ..PinNode::default()
            },
            PinNode {
                title: "Inner".into(),
                children: vec![
                    PinNode {
                        title: "Same Again".into(),
                        url: Some("https://dup.example#".into()),
                        ..PinNode::default()
                    },
                    PinNode {
                        title: "Unique".into(),
                        url: Some("https://unique.example/".into()),
                        ..PinNode::default()
                    },
                ],
                ..PinNode::default()
            },
        ],
        ..PinNode::default()
    };
    let mut skipped = 0;
    let (tabs, groups) = app.import_folder_tree(&profile, &folder, true, &mut skipped);
    assert_eq!((tabs, groups, skipped), (2, 2, 0));
    let state = app.store().snapshot();
    assert_eq!(
        state
            .tabs
            .values()
            .filter(|t| t.url.starts_with("https://dup.example/"))
            .count(),
        1
    );
}

#[test]
fn store_pages_open_a_main_window_instead_of_using_little_ardia() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let initial = app.store().snapshot().window_order[0].clone();
    let little = app
        .dispatch_action(state::Action::OpenWindow {
            kind: state::windows::WindowKind::LittleArdia,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("little window")
        .window
        .expect("little id");
    let _ = app.dispatch_action(state::Action::CloseWindow { window: initial });
    app.pump();
    let url =
        "https://chromewebstore.google.com/detail/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned();
    app.open_store_pages(&profile, std::slice::from_ref(&url));
    let state = app.store().snapshot();
    let opened = state
        .tabs
        .values()
        .find(|t| t.url == url)
        .expect("store page opened");
    assert_ne!(opened.window_id, little);
    assert_eq!(
        state.window(opened.window_id.as_str()).unwrap().kind,
        state::windows::WindowKind::Main
    );
}

#[test]
fn import_space_preserves_interleaved_pins_and_folders_across_positions() {
    for (label, position, active_setup) in [
        ("top", "top", "plain"),
        ("next-group", "nextToCurrent", "group"),
        ("next-split", "nextToCurrent", "split"),
        ("bottom", "bottom", "plain"),
    ] {
        let app = coordinator(|_| {});
        let _ = app.dispatch_action(state::Action::UpdateSettings {
            patch: state::settings::SettingsPatch::new()
                .set("newTabPosition", serde_json::json!(position)),
            from_sync: false,
        });
        let profile = app.store().snapshot().last_active_profile();
        let win = app.store().snapshot().window_order[0].clone();
        let seed_a = app
            .dispatch_action(state::Action::NewTab {
                window: win.clone(),
                tab: state::actions::NewTab {
                    url: Some("https://seed-a.example/".into()),
                    profile: Some(profile.clone()),
                    ..Default::default()
                },
            })
            .expect("seed a")
            .tab
            .expect("seed a id");
        let seed_b = app
            .dispatch_action(state::Action::NewTab {
                window: win.clone(),
                tab: state::actions::NewTab {
                    url: Some("https://seed-b.example/".into()),
                    profile: Some(profile.clone()),
                    ..Default::default()
                },
            })
            .expect("seed b")
            .tab
            .expect("seed b id");
        match active_setup {
            "group" => {
                let _ = app.dispatch_action(state::Action::GroupTabs {
                    tabs: vec![seed_a.clone(), seed_b],
                    name: "Existing".into(),
                    pinned: false,
                });
                let _ = app.dispatch_action(state::Action::ActivateTab { tab: seed_a });
            }
            "split" => {
                let _ = app.dispatch_action(state::Action::SplitTabs {
                    tabs: vec![seed_a.clone(), seed_b],
                    orientation: state::model::Orientation::Horizontal,
                });
                let _ = app.dispatch_action(state::Action::ActivateTab { tab: seed_a });
            }
            _ => {}
        }

        let pin_link = |title: &str, url: &str| crate::import_readers::PinNode {
            title: title.into(),
            url: Some(url.into()),
            ..Default::default()
        };
        let open_tab = |title: &str, url: &str| crate::import_readers::ImportedTab {
            title: title.into(),
            url: url.into(),
            ..Default::default()
        };
        let space = crate::import_readers::SpaceSuggestion {
            id: "sp-1".into(),
            name: "Main".into(),
            favorites: vec![
                open_tab("Fav 1", "https://fav1.example/"),
                open_tab("Fav 2", "https://fav2.example/"),
            ],
            pinned: vec![
                crate::import_readers::PinNode {
                    title: "Folder 1".into(),
                    children: vec![
                        pin_link("A1", "https://a1.example/"),
                        pin_link("A2", "https://a2.example/"),
                        pin_link("A3", "https://a3.example/"),
                    ],
                    ..Default::default()
                },
                pin_link("Row 1", "https://row1.example/"),
                crate::import_readers::PinNode {
                    title: "Folder 2".into(),
                    children: vec![
                        pin_link("B1", "https://b1.example/"),
                        crate::import_readers::PinNode {
                            title: "Sub".into(),
                            children: vec![
                                pin_link("S1", "https://s1.example/"),
                                pin_link("S2", "https://s2.example/"),
                            ],
                            ..Default::default()
                        },
                        pin_link("B2", "https://b2.example/"),
                    ],
                    ..Default::default()
                },
                pin_link("Row 2", "https://row2.example/"),
            ],
            open_groups: vec![
                crate::import_readers::PinNode {
                    title: "Open 1".into(),
                    children: vec![
                        pin_link("OG1A", "https://og1a.example/"),
                        pin_link("OG1B", "https://og1b.example/"),
                    ],
                    ..Default::default()
                },
                crate::import_readers::PinNode {
                    title: "Open 2".into(),
                    children: vec![
                        pin_link("OG2A", "https://og2a.example/"),
                        pin_link("OG2B", "https://og2b.example/"),
                    ],
                    ..Default::default()
                },
            ],
            tabs: vec![
                open_tab("Open A", "https://open-a.example/"),
                open_tab("Open B", "https://open-b.example/"),
                open_tab("Open C", "https://open-c.example/"),
            ],
            ..Default::default()
        };

        let (count, skipped) = app.import_space(&profile, &space);
        assert_eq!((count, skipped), (18, 0), "case={label}");

        let state = app.store().snapshot();
        let w = &state.windows[&win];
        let imported_urls: Vec<&str> = w
            .tab_ids
            .iter()
            .filter_map(|id| state.tabs.get(id))
            .filter(|t| {
                t.profile_id == profile && !t.url.is_empty() && !t.url.starts_with("https://seed-")
            })
            .map(|t| t.url.as_str())
            .collect();
        assert_eq!(
            imported_urls,
            vec![
                "https://fav1.example/",
                "https://fav2.example/",
                "https://a1.example/",
                "https://a2.example/",
                "https://a3.example/",
                "https://row1.example/",
                "https://b1.example/",
                "https://s1.example/",
                "https://s2.example/",
                "https://b2.example/",
                "https://row2.example/",
                "https://og1a.example/",
                "https://og1b.example/",
                "https://og2a.example/",
                "https://og2b.example/",
                "https://open-a.example/",
                "https://open-b.example/",
                "https://open-c.example/",
            ],
            "interleaved pins, folders, and open tabs must keep exact order for case={label}"
        );
    }
}

#[test]
fn open_store_pages_preserves_order_with_new_tab_position_top() {
    let app = coordinator(|_| {});
    let _ = app.dispatch_action(state::Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new()
            .set("newTabPosition", serde_json::json!("top")),
        from_sync: false,
    });
    let profile = app.store().snapshot().last_active_profile();
    let urls = vec![
        "https://store-a.example/".to_owned(),
        "https://store-b.example/".to_owned(),
        "https://store-c.example/".to_owned(),
    ];
    app.open_store_pages(&profile, &urls);
    let state = app.store().snapshot();
    let win = &state.windows[&state.window_order[0]];
    let opened: Vec<&str> = win
        .tab_ids
        .iter()
        .filter_map(|id| state.tabs.get(id))
        .filter(|t| !t.url.is_empty())
        .map(|t| t.url.as_str())
        .collect();
    assert_eq!(
        opened,
        vec![
            "https://store-a.example/",
            "https://store-b.example/",
            "https://store-c.example/",
        ]
    );
}

fn open_tab(url: &str) -> IncomingTab {
    IncomingTab {
        url: url.into(),
        title: url.into(),
        custom_title: None,
        pin: None,
        split_id: None,
    }
}

fn link(url: &str) -> PinNode {
    PinNode {
        title: url.into(),
        url: Some(url.into()),
        ..PinNode::default()
    }
}

fn imported_urls(app: &AppCoordinator, ids: &[state::TabId]) -> Vec<String> {
    let state = app.store().snapshot();
    ids.iter().map(|id| state.tabs[id].url.clone()).collect()
}

#[test]
fn a_tab_batch_keeps_every_screen_of_a_web_app_and_skips_true_duplicates() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let first = app.import_tab_list(
        &profile,
        &[open_tab("https://mail.example/mail/u/0/#inbox")],
        None,
        false,
    );
    assert_eq!(first.len(), 1);
    let batch = [
        "https://mail.example/mail/u/0/#inbox",
        "https://mail.example/mail/u/0/#spam",
        "https://mail.example/mail/u/0#spam",
        "https://search.example/find?q=/",
        "https://search.example/find?q=",
        "https://docs.example/page/",
        "https://docs.example/page#",
    ]
    .map(open_tab);
    let made = app.import_tab_list(&profile, &batch, None, false);
    assert_eq!(
        imported_urls(&app, &made),
        [
            "https://mail.example/mail/u/0/#spam",
            "https://search.example/find?q=/",
            "https://search.example/find?q=",
            "https://docs.example/page/",
        ]
    );
}

#[test]
fn a_pinned_folder_keeps_every_screen_of_a_web_app_and_skips_true_duplicates() {
    let app = coordinator(|_| {});
    let profile = app.store().snapshot().last_active_profile();
    let folder = PinNode {
        title: "Mail".into(),
        children: vec![
            link("https://mail.example/mail/u/0/#inbox"),
            link("https://mail.example/mail/u/0/#spam"),
            PinNode {
                title: "Nested".into(),
                children: vec![
                    link("https://mail.example/mail/u/0#inbox"),
                    link("https://search.example/find?q=/"),
                    link("https://search.example/find?q="),
                    link("https://docs.example/page/"),
                    link("https://docs.example/page#"),
                ],
                ..PinNode::default()
            },
        ],
        ..PinNode::default()
    };
    let (tabs, _) = app.import_folder_tree(&profile, &folder, true, &mut 0);
    assert_eq!(tabs, 5);
    let state = app.store().snapshot();
    let mut urls: Vec<&str> = state
        .tabs
        .values()
        .filter(|t| t.profile_id == profile && t.url.contains(".example/"))
        .map(|t| t.url.as_str())
        .collect();
    urls.sort_unstable();
    assert_eq!(
        urls,
        [
            "https://docs.example/page/",
            "https://mail.example/mail/u/0/#inbox",
            "https://mail.example/mail/u/0/#spam",
            "https://search.example/find?q=",
            "https://search.example/find?q=/",
        ]
    );
}

pub(crate) type SentByProfile =
    Arc<parking_lot::Mutex<std::collections::BTreeMap<String, Vec<String>>>>;
type TaskQueue = std::rc::Rc<std::cell::RefCell<Vec<crate::coordinator::LocalTask>>>;

pub(crate) fn record_cookies(engine: &engine::MockBrowserEngine, sent: SentByProfile) {
    engine.set_service_handler("ac_cookies_import", move |dir, args| {
        let names = args["cookies"].as_array().map_or(&[][..], Vec::as_slice);
        sent.lock().entry(dir.to_owned()).or_default().extend(
            names
                .iter()
                .map(|c| c["name"].as_str().unwrap_or_default().to_owned()),
        );
        Ok(json!({ "imported": names.len() }))
    });
}

fn test_cookie(name: &str) -> Cookie {
    Cookie {
        domain: ".example.com".into(),
        name: name.into(),
        value: zeroize::Zeroizing::new("v".into()),
        path: "/".into(),
        created: None,
        expires: None,
        last_access: None,
        secure: true,
        http_only: false,
        same_site: "lax",
        priority: "medium",
        source_scheme: "secure",
        source_port: 443,
        partition: None,
    }
}

fn test_credential(url: &str) -> Credential {
    Credential {
        url: url.into(),
        username: "alex".into(),
        password: zeroize::Zeroizing::new("pw".into()),
        realm: None,
    }
}

fn test_space(id: &str, name: &str, container: Option<i64>) -> SpaceSuggestion {
    SpaceSuggestion {
        id: id.into(),
        name: name.into(),
        container,
        ..SpaceSuggestion::default()
    }
}

fn synthetic_plan(source_id: &str, source_name: &str, kinds: &[&str]) -> ImportPlan {
    ImportPlan {
        source_id: source_id.into(),
        source_name: source_name.into(),
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
        ..ImportPlan::default()
    }
}

pub(crate) fn profile_dirs(app: &AppCoordinator) -> std::collections::BTreeMap<String, String> {
    let state = app.store().snapshot();
    let mut out = std::collections::BTreeMap::new();
    for id in state.profile_order.iter() {
        let _ = app.resolve_profile(id);
        if let (Some(profile), Some(dir)) =
            (state.profile(id.as_str()), app.service_profile_dir(id))
        {
            out.insert(profile.name.clone(), dir);
        }
    }
    out
}

pub(crate) fn map_by_owner<T>(
    app: &AppCoordinator,
    by_dir: std::collections::BTreeMap<String, T>,
) -> std::collections::BTreeMap<String, T> {
    let state = app.store().snapshot();
    let mut owner_of = std::collections::HashMap::new();
    for id in state.profile_order.iter() {
        let _ = app.resolve_profile(id);
        if let (Some(profile), Some(dir)) =
            (state.profile(id.as_str()), app.service_profile_dir(id))
        {
            owner_of.entry(dir).or_insert_with(|| profile.name.clone());
        }
    }
    by_dir
        .into_iter()
        .map(|(dir, value)| {
            let owner = owner_of
                .remove(&dir)
                .unwrap_or_else(|| panic!("no profile owns {dir}"));
            (owner, value)
        })
        .collect()
}

fn defer_spawner(app: &AppCoordinator) -> TaskQueue {
    let tasks: TaskQueue = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&tasks);
    app.attach_spawner(move |task| sink.borrow_mut().push(task));
    tasks
}

fn drain_import_tasks(app: &AppCoordinator, tasks: &TaskQueue) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut cx = std::task::Context::from_waker(futures::task::noop_waker_ref());
    while !app.import_progress().is_some_and(|p| p.finished) {
        assert!(std::time::Instant::now() < deadline, "the import finishes");
        app.pump();
        app.poll_parked();
        let pending = std::mem::take(&mut *tasks.borrow_mut());
        let mut still = Vec::new();
        for mut task in pending {
            if task.as_mut().poll(&mut cx).is_pending() {
                still.push(task);
            }
        }
        tasks.borrow_mut().extend(still);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn zen_container_password_failure_marks_passwords_failed_without_doubling_done() {
    let _serial = crate::telemetry::test_client::serial();
    let fail_folder = Arc::new(parking_lot::Mutex::new(None::<String>));
    let failed_dir = Arc::new(parking_lot::Mutex::new(None::<String>));
    let calls = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let (target_folder, failed, seen) = (
        Arc::clone(&fail_folder),
        Arc::clone(&failed_dir),
        Arc::clone(&calls),
    );
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |dir, _| {
            seen.lock().push(dir.to_owned());
            let matches_bank = target_folder.lock().as_deref().is_some_and(|folder| {
                std::path::Path::new(dir)
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    == Some(folder)
            });
            if matches_bank {
                *failed.lock() = Some(dir.to_owned());
                Err(engine::EngineError::Failed("keychain locked".into()))
            } else {
                Ok(json!({ "ok": true }))
            }
        });
    });
    let tasks = defer_spawner(&app);
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        passwords: Some(Ok(vec![test_credential("https://one.example/")])),
        ..ReadProfile::default()
    }];
    let run = begin(&app, &plan);
    let cancel = Arc::new(AtomicBool::new(false));
    app.apply_import(run, &cancel, plan, Ok(read), None);
    {
        let state = app.store().snapshot();
        let bank = state
            .profile_order
            .iter()
            .find(|id| state.profile(id.as_str()).is_some_and(|p| p.name == "Bank"))
            .expect("Bank profile created");
        *fail_folder.lock() = Some(crate::reconcile::chromium_profile_folder(
            &state.engine_profile(bank),
        ));
    }
    drain_import_tasks(&app, &tasks);
    let dirs = profile_dirs(&app);
    assert_eq!(failed_dir.lock().as_deref(), Some(dirs["Bank"].as_str()));
    assert_eq!(calls.lock().len(), 3);
    let passwords = stage(&app, "passwords");
    assert_eq!(passwords.done, 1);
    assert!(
        matches!(passwords.state, StageState::Failed(ref msg) if msg.contains("keychain locked")),
        "{passwords:?}"
    );
}

#[test]
fn zen_destination_password_failure_still_reports_partial_import() {
    let _serial = crate::telemetry::test_client::serial();
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_passwords_add", |_, _| Ok(json!({ "ok": true })));
    });
    let tasks = defer_spawner(&app);
    let home_id = app.store().snapshot().last_active_profile();
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        passwords: Some(Ok(vec![
            test_credential("https://one.example/"),
            test_credential("https://two.example/"),
        ])),
        ..ReadProfile::default()
    }];
    let run = begin(&app, &plan);
    let cancel = Arc::new(AtomicBool::new(false));
    app.apply_import(run, &cancel, plan, Ok(read), None);
    app.dispatch_action(state::Action::DeleteProfile { profile: home_id })
        .unwrap();
    drain_import_tasks(&app, &tasks);
    let passwords = stage(&app, "passwords");
    assert_eq!(passwords.done, 2);
    assert!(matches!(passwords.state, StageState::Failed(_)));
    let shortfall = ui::import::shortfall(&app.import_progress().unwrap()).unwrap();
    assert_eq!(
        shortfall.failed,
        vec!["Passwords: only part was imported".to_owned()]
    );

    let all_fail = coordinator(|engine| {
        engine.set_service_handler("ac_passwords_add", |_, _| {
            Err(engine::EngineError::Failed("keychain locked".into()))
        });
    });
    apply_counted(
        &all_fail,
        synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]),
        vec![ReadProfile {
            spaces: Some(Ok(vec![
                test_space("home", "Home", None),
                test_space("work", "Work", Some(2)),
            ])),
            passwords: Some(Ok(vec![test_credential("https://one.example/")])),
            ..ReadProfile::default()
        }],
        None,
    );
    let passwords = stage(&all_fail, "passwords");
    assert_eq!(passwords.done, 0);
    let shortfall = ui::import::shortfall(&all_fail.import_progress().unwrap()).unwrap();
    assert_eq!(shortfall.failed, vec!["Passwords import failed".to_owned()]);
}

#[test]
fn zen_all_container_import_skips_empty_destination_cookie_and_password_jobs() {
    use std::sync::atomic::AtomicUsize;
    let _serial = crate::telemetry::test_client::serial();
    let cookies: SentByProfile = Arc::default();
    let password_calls = Arc::new(AtomicUsize::new(0));
    let (sent_cookies, counted_passwords) = (Arc::clone(&cookies), Arc::clone(&password_calls));
    let app = coordinator(move |engine| {
        record_cookies(engine, sent_cookies);
        engine.set_service_handler("ac_passwords_add", move |_, _| {
            counted_passwords.fetch_add(1, Ordering::SeqCst);
            Ok(json!({ "ok": true }))
        });
    });
    let tasks = defer_spawner(&app);
    let work_id = app.store().snapshot().last_active_profile();
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "cookies", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        cookies: Some(Ok(Vec::new())),
        container_cookies: std::collections::BTreeMap::from([
            (2, Vec::new()),
            (3, vec![test_cookie("bank")]),
        ]),
        passwords: Some(Ok(Vec::new())),
        ..ReadProfile::default()
    }];
    let run = begin(&app, &plan);
    let cancel = Arc::new(AtomicBool::new(false));
    app.apply_import(run, &cancel, plan, Ok(read), None);
    assert_eq!(
        app.store()
            .snapshot()
            .profile(work_id.as_str())
            .unwrap()
            .name,
        "Work"
    );
    app.dispatch_action(state::Action::DeleteProfile {
        profile: work_id.clone(),
    })
    .unwrap();
    assert!(app.store().snapshot().profile(work_id.as_str()).is_none());
    drain_import_tasks(&app, &tasks);
    let cookies_stage = stage(&app, "cookies");
    assert_eq!(
        (cookies_stage.done, cookies_stage.state),
        (1, StageState::Done)
    );
    let passwords_stage = stage(&app, "passwords");
    assert_eq!(
        (passwords_stage.done, passwords_stage.state),
        (0, StageState::Done)
    );
    assert_eq!(
        map_by_owner(&app, std::mem::take(&mut *cookies.lock())),
        std::collections::BTreeMap::from([("Bank".to_owned(), vec!["bank".to_owned()])])
    );
    assert_eq!(password_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn zen_replaced_shared_profile_does_not_write_passwords_twice() {
    let _serial = crate::telemetry::test_client::serial();
    let dirs = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&dirs);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |dir, _| {
            seen.lock().push(dir.to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let starter = app.store().snapshot().last_active_profile();
    let work = app
        .dispatch_action(state::Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap()
        .profile
        .expect("Work profile");
    app.dispatch_action(state::Action::ShareProfileData {
        profile: work.clone(),
        with: starter.clone(),
    })
    .unwrap();
    app.pump();
    {
        let state = app.store().snapshot();
        assert_eq!(state.engine_profile(&work), state.engine_profile(&starter));
    }
    let mut plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]);
    plan.target = Some(starter.clone());
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
        ])),
        passwords: Some(Ok(vec![test_credential("https://shared.example/")])),
        ..ReadProfile::default()
    }];
    app.hold_confirmations();
    let run = begin(&app, &plan);
    app.apply_import_after_asking(run, Arc::new(AtomicBool::new(false)), plan, Ok(read), None);
    let mut asked = 0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.import_progress().is_some_and(|p| p.finished) {
        assert!(std::time::Instant::now() < deadline, "the import finishes");
        if app.held_confirmations() > 0 {
            asked += app.held_confirmations();
            app.answer_held_confirmations(::platform::OsKind::current().is_linux());
            app.hold_confirmations();
        }
        app.pump();
        app.poll_parked();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(asked, 1);
    assert_eq!(app.store().snapshot().profile_order.len(), 2);
    let starter_dir = app.service_profile_dir(&starter).unwrap();
    assert_eq!(dirs.lock().as_slice(), std::slice::from_ref(&starter_dir));
    let passwords = stage(&app, "passwords");
    assert_eq!((passwords.done, passwords.state), (1, StageState::Done));
}

#[test]
fn zen_routing_when_uncontained_space_is_not_first_and_spaces_share_container() {
    let cookies: SentByProfile = Arc::default();
    let passwords: SentByProfile = Arc::default();
    let (sent_cookies, sent_passwords) = (Arc::clone(&cookies), Arc::clone(&passwords));
    let app = coordinator(move |engine| {
        record_cookies(engine, sent_cookies);
        engine.set_service_handler("ac_passwords_add", move |dir, args| {
            sent_passwords
                .lock()
                .entry(dir.to_owned())
                .or_default()
                .push(args["origin"].as_str().unwrap_or_default().to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "cookies", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("work-a", "WorkA", Some(2)),
            test_space("home", "Home", None),
            test_space("work-b", "WorkB", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        cookies: Some(Ok(vec![test_cookie("home")])),
        container_cookies: std::collections::BTreeMap::from([
            (2, vec![test_cookie("work")]),
            (3, vec![test_cookie("bank")]),
        ]),
        passwords: Some(Ok(vec![test_credential("https://shared.example/")])),
        ..ReadProfile::default()
    }];
    apply(&app, plan, read);
    let dirs = profile_dirs(&app);
    assert_eq!(dirs["WorkA"], dirs["WorkB"]);
    assert_ne!(dirs["Home"], dirs["WorkA"]);
    assert_ne!(dirs["Home"], dirs["Bank"]);
    assert_ne!(dirs["WorkA"], dirs["Bank"]);
    assert_eq!(
        map_by_owner(&app, std::mem::take(&mut *cookies.lock())),
        std::collections::BTreeMap::from([
            ("Bank".to_owned(), vec!["bank".to_owned()]),
            ("Home".to_owned(), vec!["home".to_owned()]),
            ("WorkA".to_owned(), vec!["work".to_owned()]),
        ])
    );
    let password_counts: std::collections::BTreeMap<String, usize> =
        std::mem::take(&mut *passwords.lock())
            .into_iter()
            .map(|(dir, origins)| (dir, origins.len()))
            .collect();
    assert_eq!(
        map_by_owner(&app, password_counts),
        std::collections::BTreeMap::from([
            ("Bank".to_owned(), 1),
            ("Home".to_owned(), 1),
            ("WorkA".to_owned(), 1),
        ])
    );
    let cookies_stage = stage(&app, "cookies");
    assert_eq!(
        (cookies_stage.done, cookies_stage.state),
        (3, StageState::Done)
    );
    let passwords_stage = stage(&app, "passwords");
    assert_eq!(
        (passwords_stage.done, passwords_stage.state),
        (1, StageState::Done)
    );
}

#[test]
fn zen_missing_container_home_fails_cookies_without_leaking_to_destination() {
    let cookies: SentByProfile = Arc::default();
    let sent_cookies = Arc::clone(&cookies);
    let app = coordinator(move |engine| {
        record_cookies(engine, sent_cookies);
    });
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "cookies"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![test_space("home", "Home", None)])),
        cookies: Some(Ok(vec![test_cookie("home")])),
        container_cookies: std::collections::BTreeMap::from([(
            2,
            vec![test_cookie("secret_work")],
        )]),
        ..ReadProfile::default()
    }];
    apply(&app, plan, read);
    assert_eq!(
        map_by_owner(&app, std::mem::take(&mut *cookies.lock())),
        std::collections::BTreeMap::from([("Home".to_owned(), vec!["home".to_owned()])])
    );
    let cookies_stage = stage(&app, "cookies");
    assert_eq!(cookies_stage.done, 1);
    assert_eq!(
        cookies_stage.state,
        StageState::Failed("1 cookie: the profile isn't open".into())
    );
}

#[test]
fn zen_cancelling_mid_container_import_stops_remaining_containers() {
    use std::sync::atomic::AtomicUsize;
    let _serial = crate::telemetry::test_client::serial();
    let cancel = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let (stop, counted) = (Arc::clone(&cancel), Arc::clone(&calls));
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_cookies_import", move |_, args| {
            counted.fetch_add(1, Ordering::SeqCst);
            stop.store(true, Ordering::Release);
            let sent = args["cookies"].as_array().map_or(0, Vec::len);
            Ok(json!({ "imported": sent }))
        });
    });
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "cookies"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        cookies: Some(Ok(vec![test_cookie("home")])),
        container_cookies: std::collections::BTreeMap::from([
            (2, vec![test_cookie("work")]),
            (3, vec![test_cookie("bank")]),
        ]),
        ..ReadProfile::default()
    }];
    let run = begin(&app, &plan);
    app.apply_import(run, &cancel, plan, Ok(read), None);
    settle(&app);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn arc_multi_space_import_writes_passwords_once() {
    let sent = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&sent);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |dir, _| {
            seen.lock().push(dir.to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let plan = synthetic_plan("arc", "Arc", &["spaces", "tabs", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("personal", "Personal", None),
            test_space("work", "Work", None),
        ])),
        passwords: Some(Ok(vec![test_credential("https://arc.example/")])),
        ..ReadProfile::default()
    }];
    apply(&app, plan, read);
    let dirs = profile_dirs(&app);
    assert_eq!(dirs["Personal"], dirs["Work"]);
    assert_eq!(
        sent.lock().as_slice(),
        std::slice::from_ref(&dirs["Personal"])
    );
    let passwords = stage(&app, "passwords");
    assert_eq!((passwords.done, passwords.state), (1, StageState::Done));
}

fn queued_events(client: &telemetry::Client, name: &str) -> Vec<Value> {
    assert!(
        client.persist_now(std::time::Duration::from_secs(2)),
        "telemetry queue persisted"
    );
    let path = client.data_dir().join(telemetry::client::QUEUE_DOC);
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    doc["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|event| event["event"] == name)
        .map(|event| event["properties"].clone())
        .collect()
}

#[test]
fn zen_logins_copied_to_every_container_report_one_password_import() {
    let started = crate::telemetry::test_client::start_isolated(true);
    let consent = telemetry::consent_now();
    let sent: SentByProfile = Arc::default();
    let seen = Arc::clone(&sent);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |dir, args| {
            seen.lock()
                .entry(dir.to_owned())
                .or_default()
                .push(args["origin"].as_str().unwrap_or_default().to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        passwords: Some(Ok(vec![
            test_credential("https://one.example/"),
            test_credential("https://two.example/"),
        ])),
        ..ReadProfile::default()
    }];
    apply_counted(
        &app,
        synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]),
        read,
        consent,
    );
    let dirs = profile_dirs(&app);
    assert_eq!(dirs.len(), 3);
    let by_dir = std::mem::take(&mut *sent.lock());
    assert_eq!(by_dir.len(), 3);
    assert!(by_dir.values().all(|origins| origins.len() == 2));
    let events = queued_events(&started.client, "password_import");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["source"], "browser");
    assert_eq!(events[0]["tried"], 2);
    assert_eq!(events[0]["saved"], 2);
    assert_eq!(events[0]["refused"], 0);
    assert_eq!(events[0]["not_landed"], 0);
    assert_eq!(events[0]["other"], 0);
    assert_eq!(started.client.dev_state().queued_events, 1);
}

#[test]
fn password_import_reports_once_when_destination_never_opens() {
    let started = crate::telemetry::test_client::start_isolated(true);
    let consent = telemetry::consent_now();
    let sent: SentByProfile = Arc::default();
    let seen = Arc::clone(&sent);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |dir, args| {
            seen.lock()
                .entry(dir.to_owned())
                .or_default()
                .push(args["origin"].as_str().unwrap_or_default().to_owned());
            Ok(json!({ "ok": true }))
        });
    });
    let tasks = defer_spawner(&app);
    let home_id = app.store().snapshot().last_active_profile();
    let plan = synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]);
    let read = vec![ReadProfile {
        spaces: Some(Ok(vec![
            test_space("home", "Home", None),
            test_space("work", "Work", Some(2)),
            test_space("bank", "Bank", Some(3)),
        ])),
        passwords: Some(Ok(vec![
            test_credential("https://one.example/"),
            test_credential("https://two.example/"),
        ])),
        ..ReadProfile::default()
    }];
    let run = begin(&app, &plan);
    let cancel = Arc::new(AtomicBool::new(false));
    app.apply_import(run, &cancel, plan, Ok(read), consent);
    app.dispatch_action(state::Action::DeleteProfile { profile: home_id })
        .unwrap();
    drain_import_tasks(&app, &tasks);
    let by_dir = std::mem::take(&mut *sent.lock());
    assert_eq!(by_dir.len(), 2);
    assert!(by_dir.values().all(|origins| origins.len() == 2));
    let events = queued_events(&started.client, "password_import");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["source"], "browser");
    assert_eq!(events[0]["tried"], 2);
    assert_eq!(events[0]["saved"], 2);
    assert_eq!(events[0]["other"], 0);
}

#[test]
fn password_import_skips_event_when_no_login_reaches_the_engine() {
    let started = crate::telemetry::test_client::start_isolated(true);
    let consent = telemetry::consent_now();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let app = coordinator(move |engine| {
        engine.set_service_handler("ac_passwords_add", move |_, _| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(json!({ "ok": true }))
        });
    });
    let empty_pw = Credential {
        url: "https://empty.example/".into(),
        username: "alex".into(),
        password: zeroize::Zeroizing::new(String::new()),
        realm: None,
    };
    let bad_origin = Credential {
        url: "https://alex@bank.example/".into(),
        username: "alex".into(),
        password: zeroize::Zeroizing::new("pw".into()),
        realm: None,
    };
    apply_counted(
        &app,
        synthetic_plan("zen", "Zen", &["spaces", "tabs", "passwords"]),
        vec![ReadProfile {
            spaces: Some(Ok(vec![
                test_space("home", "Home", None),
                test_space("work", "Work", Some(2)),
            ])),
            passwords: Some(Ok(vec![empty_pw, bad_origin])),
            ..ReadProfile::default()
        }],
        consent.clone(),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(queued_events(&started.client, "password_import").is_empty());

    let profile = app.store().snapshot().last_active_profile();
    let cancelled = Arc::new(AtomicBool::new(true));
    let reported = std::rc::Rc::new(std::cell::Cell::new(false));
    let pending = telemetry::counts::counting_under(consent, || {
        app.import_passwords(
            &profile,
            vec![test_credential("https://one.example/")],
            &cancelled,
            std::rc::Rc::clone(&reported),
        )
        .unwrap()
    });
    let (saved, problems) = futures::executor::block_on(pending);
    assert_eq!((saved, problems.len()), (0, 0));
    assert!(!reported.get());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(queued_events(&started.client, "password_import").is_empty());
}

#[test]
fn non_zen_and_multi_profile_imports_still_report_password_import() {
    for (source_id, source_name, spaces) in [
        (
            "arc",
            "Arc",
            Some(Ok(vec![
                test_space("personal", "Personal", None),
                test_space("work", "Work", None),
            ])),
        ),
        ("chrome", "Chrome", None),
        ("firefox", "Firefox", None),
        ("dia", "Dia", None),
        ("safari", "Safari", None),
    ] {
        let started = crate::telemetry::test_client::start_isolated(true);
        let consent = telemetry::consent_now();
        let app = coordinator(|engine| {
            engine.set_service_handler("ac_passwords_add", |_, _| Ok(json!({ "ok": true })));
        });
        let kinds: &[&str] = if spaces.is_some() {
            &["spaces", "tabs", "passwords"]
        } else {
            &["passwords"]
        };
        apply_counted(
            &app,
            synthetic_plan(source_id, source_name, kinds),
            vec![ReadProfile {
                spaces,
                passwords: Some(Ok(vec![
                    test_credential("https://one.example/"),
                    test_credential("https://two.example/"),
                ])),
                ..ReadProfile::default()
            }],
            consent,
        );
        let events = queued_events(&started.client, "password_import");
        assert_eq!(events.len(), 1, "{source_id}: {events:?}");
        assert_eq!(events[0]["source"], "browser", "{source_id}");
        assert_eq!(events[0]["tried"], 2, "{source_id}");
        assert_eq!(events[0]["saved"], 2, "{source_id}");
        assert_eq!(events[0]["other"], 0, "{source_id}");
    }

    let started = crate::telemetry::test_client::start_isolated(true);
    let consent = telemetry::consent_now();
    let app = coordinator(|engine| {
        engine.set_service_handler("ac_passwords_add", |_, _| Ok(json!({ "ok": true })));
    });
    apply_counted(
        &app,
        synthetic_plan("chrome", "Chrome", &["passwords"]),
        vec![
            ReadProfile {
                name: "First".into(),
                passwords: Some(Ok(vec![test_credential("https://one.example/")])),
                ..ReadProfile::default()
            },
            ReadProfile {
                name: "Second".into(),
                passwords: Some(Ok(vec![
                    test_credential("https://two.example/"),
                    test_credential("https://three.example/"),
                ])),
                ..ReadProfile::default()
            },
        ],
        consent,
    );
    let events = queued_events(&started.client, "password_import");
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0]["tried"], 1);
    assert_eq!(events[1]["tried"], 2);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reused {
    No,
    OwnStore,
    TargetStore,
}

#[derive(Default)]
struct Routed {
    calls: Vec<(String, String)>,
    expected: Vec<(String, String)>,
    finished: bool,
}

fn route_zen_containers(
    containers: &[Option<i64>],
    reused: &[Reused],
    cancel_after: Option<usize>,
) -> Routed {
    let _serial = crate::telemetry::test_client::serial();
    let calls = Arc::new(parking_lot::Mutex::new(Vec::<(String, String)>::new()));
    let cancel = Arc::new(AtomicBool::new(false));
    let app = coordinator(|engine| {
        for (service, field) in [
            ("ac_cookies_import", "cookies"),
            ("ac_passwords_add", "origin"),
        ] {
            let (seen, stop) = (Arc::clone(&calls), Arc::clone(&cancel));
            engine.set_service_handler(service, move |dir, args| {
                let sent: Vec<String> = match &args[field] {
                    Value::Array(cookies) => cookies
                        .iter()
                        .map(|c| c["name"].as_str().unwrap_or_default().to_owned())
                        .collect(),
                    origin => vec![origin.as_str().unwrap_or_default().to_owned()],
                };
                let mut seen = seen.lock();
                let imported = sent.len();
                seen.extend(sent.into_iter().map(|what| (dir.to_owned(), what)));
                if Some(seen.len()) == cancel_after {
                    stop.store(true, Ordering::Release);
                }
                Ok(json!({ "ok": true, "imported": imported }))
            });
        }
    });
    let tasks = defer_spawner(&app);
    let mut cx = std::task::Context::from_waker(futures::task::noop_waker_ref());
    let resolve_all = |app: &AppCoordinator, tasks: &TaskQueue, cx: &mut std::task::Context<'_>| {
        let before = tasks.borrow().len();
        for id in app.store().snapshot().profile_order.iter() {
            let _ = app.resolve_profile(id);
        }
        let added = tasks.borrow_mut().split_off(before);
        let still: Vec<_> = added
            .into_iter()
            .filter_map(|mut task| task.as_mut().poll(cx).is_pending().then_some(task))
            .collect();
        tasks.borrow_mut().extend(still);
    };
    let target = app.store().snapshot().last_active_profile();
    let head = containers.iter().position(Option::is_none).unwrap_or(0);
    let mut homes: Vec<Option<ProfileId>> = vec![None; containers.len()];
    let mut reuse_of: Vec<Reused> = vec![Reused::No; containers.len()];
    homes[head] = Some(target.clone());
    let others = (0..containers.len()).filter(|n| *n != head);
    for (n, reuse) in others.zip(reused) {
        reuse_of[n] = *reuse;
        if *reuse == Reused::No {
            continue;
        }
        let made = app
            .dispatch_action(state::Action::CreateProfile {
                name: format!("Space {n}"),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .unwrap();
        if *reuse == Reused::TargetStore {
            app.dispatch_action(state::Action::ShareProfileData {
                profile: made.clone(),
                with: target.clone(),
            })
            .unwrap();
        }
        homes[n] = Some(made);
    }
    app.pump();
    resolve_all(&app, &tasks, &mut cx);
    let target_dir = app.service_profile_dir(&target).unwrap();
    let pre_dirs: Vec<Option<String>> = homes
        .iter()
        .map(|home| home.as_ref().map(|id| app.service_profile_dir(id).unwrap()))
        .collect();
    let before = app.store().snapshot().profile_order.len();
    let outcome = crate::import_readers::firefox::CookieOutcome {
        by_container: [0, 1, 2, 9]
            .map(|c| (c, vec![test_cookie(&format!("cookie {c}"))]))
            .into(),
        skipped: 0,
    };
    let chosen: Vec<i64> = containers.iter().map(|c| c.unwrap_or(0)).collect();
    let (mut kept, _) = outcome.keeping(&chosen);
    let mut plan = synthetic_plan("zen", "Zen", &["spaces", "cookies", "passwords"]);
    plan.target = Some(target);
    let read = vec![ReadProfile {
        spaces: Some(Ok(containers
            .iter()
            .enumerate()
            .map(|(n, c)| test_space(&format!("s{n}"), &format!("Space {n}"), *c))
            .collect())),
        cookies: Some(Ok(kept.remove(&0).unwrap_or_default())),
        container_cookies: kept,
        passwords: Some(Ok(vec![test_credential("https://login.example/")])),
        ..ReadProfile::default()
    }];
    app.hold_confirmations();
    let run = begin(&app, &plan);
    let spawned_before = tasks.borrow().len();
    app.apply_import_after_asking(run, Arc::clone(&cancel), plan, Ok(read), None);
    let mut import_task = if tasks.borrow().len() > spawned_before {
        tasks.borrow_mut().pop()
    } else {
        None
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let finished = || app.import_progress().is_some_and(|p| p.finished);
    while let Some(mut task) = import_task.take() {
        assert!(
            std::time::Instant::now() < deadline,
            "the import settles: {containers:?} {reused:?} cancel={cancel_after:?} finished={}",
            finished()
        );
        if app.held_confirmations() > 0 {
            app.answer_held_confirmations(::platform::OsKind::current().is_linux());
            app.hold_confirmations();
        }
        resolve_all(&app, &tasks, &mut cx);
        app.pump();
        app.poll_parked();
        let before_poll = tasks.borrow().len();
        if task.as_mut().poll(&mut cx).is_pending() {
            import_task = Some(task);
        } else if tasks.borrow().len() > before_poll {
            import_task = tasks.borrow_mut().pop();
        }
        std::thread::yield_now();
    }
    let state = app.store().snapshot();
    let fresh = homes.iter().filter(|home| home.is_none()).count();
    assert_eq!(state.profile_order.len(), before + fresh);
    resolve_all(&app, &tasks, &mut cx);
    let space_dirs: Vec<String> = (0..containers.len())
        .map(|n| {
            let id = homes[n].clone().unwrap_or_else(|| {
                let name = format!("Space {n}");
                state
                    .profile_order
                    .iter()
                    .find(|id| state.profile(id.as_str()).is_some_and(|p| p.name == name))
                    .cloned()
                    .unwrap()
            });
            app.service_profile_dir(&id).unwrap()
        })
        .collect();
    assert_eq!(space_dirs[head], target_dir);
    let mut fresh_head_dirs: HashSet<&str> = HashSet::new();
    let pre_set: HashSet<&str> = pre_dirs.iter().flatten().map(String::as_str).collect();
    for n in 0..containers.len() {
        let first = chosen.iter().position(|c| *c == chosen[n]).unwrap();
        match reuse_of[n] {
            Reused::OwnStore => {
                assert_eq!(space_dirs[n], pre_dirs[n].as_deref().unwrap());
                assert_ne!(space_dirs[n], target_dir);
            }
            Reused::TargetStore => {
                assert_eq!(space_dirs[n], target_dir);
            }
            Reused::No if n == head => {
                assert_eq!(space_dirs[n], target_dir);
            }
            Reused::No if n == first => {
                assert!(!pre_set.contains(space_dirs[n].as_str()));
                assert!(fresh_head_dirs.insert(space_dirs[n].as_str()));
            }
            Reused::No => {
                assert_eq!(space_dirs[n], space_dirs[first]);
            }
        }
    }
    let mut expected = std::collections::BTreeSet::new();
    for container in chosen.iter().filter(|_| cancel_after.is_none()) {
        let first = chosen.iter().position(|c| c == container).unwrap();
        let dir = space_dirs[first].clone();
        expected.insert((dir.clone(), format!("cookie {container}")));
        expected.insert((dir, "https://login.example".to_owned()));
    }
    Routed {
        calls: std::mem::take(&mut *calls.lock()),
        expected: expected.into_iter().collect(),
        finished: finished(),
    }
}

fn zen_routing_stays_in_its_container(containers: &[Option<i64>]) {
    let kinds = [Reused::No, Reused::OwnStore, Reused::TargetStore];
    let others = containers.len() - 1;
    for pick in 0..kinds.len().pow(others as u32) {
        let reused: Vec<Reused> = (0..others)
            .map(|n| kinds[pick / kinds.len().pow(n as u32) % kinds.len()])
            .collect();
        let case = format!("{containers:?} {reused:?}");
        let whole = route_zen_containers(containers, &reused, None);
        assert!(whole.finished, "{case}");
        let mut calls = whole.calls.clone();
        calls.sort();
        assert_eq!(calls, whole.expected, "{case}");
        for after in 1..=whole.calls.len() {
            let stopped = route_zen_containers(containers, &reused, Some(after));
            assert!(!stopped.finished, "{case} stopped after {after}");
            assert_eq!(
                stopped.calls,
                whole.calls[..after],
                "{case} stopped after {after}"
            );
        }
    }
}

#[test]
fn every_zen_container_routing_reaches_only_its_own_store() {
    let kinds = [None, Some(1), Some(2)];
    for spaces in 1..=3u32 {
        for pick in 0..kinds.len().pow(spaces) {
            let containers: Vec<Option<i64>> = (0..spaces)
                .map(|n| kinds[pick / kinds.len().pow(n) % kinds.len()])
                .collect();
            zen_routing_stays_in_its_container(&containers);
        }
    }
}
