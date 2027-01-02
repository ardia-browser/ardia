use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use browsing::history::DAY_MS;
use engine::{BrowserEngine, MockBrowserEngine};
use futures::executor::block_on;
use serde_json::json;
use state::ids::IdGen;
use state::persistence::session::{LoadOptions, SessionData};
use state::windows::WindowKind;
use state::{Action, BrowserState, BrowserStore, TabId};

use super::host::load_or_create_master_key;
use super::payload::{MAX_PAYLOAD_BYTES, Order, chromium_script, parse_capture, webkit_script};
use super::*;
use crate::secrets::SecretStore;

const PAGE: &str = "https://feed.example/home";

struct Fixture {
    app: Arc<AppCoordinator>,
    tab: TabId,
    profile: ProfileId,
    dir: tempfile::TempDir,
    _scope: crate::control_scope::Entered,
}

fn fixture(settings: Settings) -> Fixture {
    let scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(BrowserStore::in_memory(
        BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 1),
        IdGen::with_launch("history-index"),
    ));
    let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
    let app = AppCoordinator::new(
        store,
        engine,
        crate::CoordinatorConfig {
            data_dir: Some(dir.path().to_path_buf()),
            scratch: true,
            ..Default::default()
        },
    );
    app.dispatch_quietly(Action::OpenWindow {
        kind: WindowKind::Main,
        profile: None,
        url: Some(PAGE.into()),
        frame: None,
    });
    let state = app.store().snapshot();
    let window = state.window_order.last().cloned().unwrap();
    let listed = state.active_tab(window.as_str()).unwrap();
    let (tab, profile) = (listed.id.clone(), listed.profile_id.clone());
    app.record_visit(&tab, "Home", Some(PAGE), None);
    let fixture = Fixture {
        app,
        tab,
        profile,
        dir,
        _scope: scope,
    };
    fixture.set(settings);
    fixture
}

fn on() -> Settings {
    Settings {
        history_full_text_enabled: true,
        ..Default::default()
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what} never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Fixture {
    fn set(&self, settings: Settings) {
        let patch = [
            (
                "historyFullTextEnabled",
                json!(settings.history_full_text_enabled),
            ),
            (
                "historyFullTextBlockRules",
                json!(settings.history_full_text_block_rules),
            ),
        ];
        for (key, value) in patch {
            self.app.dispatch_quietly(Action::UpdateSettings {
                patch: state::settings::SettingsPatch(vec![(key.to_owned(), value)]),
                from_sync: false,
            });
        }
        self.app.sync_history_index_settings(&settings);
    }

    fn capture(&self, found: &serde_json::Value) {
        let capture = parse_capture(&found.to_string()).unwrap();
        self.app.index_capture(&self.heard(), &capture);
    }

    fn heard(&self) -> host::Heard {
        host::Heard {
            tab: self.tab.clone(),
            profile: self.profile.clone(),
            unchanged: self.app.history_index.lock().deletions.since_now(),
            raw: String::new(),
        }
    }

    fn find(&self, query: &str) -> Result<Vec<String>, IndexStatus> {
        let hits =
            block_on(self.app.search_full_text_history(&self.profile, query, 20)).unwrap()?;
        Ok(hits.into_iter().map(|hit| hit.url).collect())
    }

    fn pages(&self) -> u64 {
        block_on(self.app.history_index_stats())
            .unwrap()
            .map_or(0, |stats| stats.pages)
    }

    fn purge(&self, purge: Purge) -> usize {
        block_on(self.app.purge_history_index(purge))
            .unwrap()
            .unwrap()
    }
}

fn feed() -> serde_json::Value {
    json!({
        "pages": [{ "url": PAGE, "title": "Home", "keep": false, "runs": [["timeline heading"]] }],
        "items": [
            { "url": "https://feed.example/jane/status/123", "source": PAGE, "title": "Jane", "runs": [["quantum chips"], ["link text", "https://example.com/post"]] },
            { "url": "https://feed.example/ads/1", "source": PAGE, "title": "Ad", "runs": [["quantum savings"]] }
        ]
    })
}

#[test]
fn captures_are_parsed_strictly_and_bounded() {
    for bad in [
        "",
        "null",
        "{\"pages\":1}",
        "{\"pages\":[{\"runs\":[[]]}]}",
        "{\"pages\":[{\"runs\":[[\"a\",\"b\",\"c\"]]}]}",
        "{\"items\":[{\"url\":5}]}",
    ] {
        assert_eq!(parse_capture(bad), None, "{bad}");
    }
    assert_eq!(parse_capture("{}"), Some(Default::default()));
    let huge = json!({ "pages": [{ "title": "x".repeat(MAX_PAYLOAD_BYTES) }] });
    assert_eq!(parse_capture(&huge.to_string()), None);
    let many: Vec<_> = (0..200).map(|_| json!({})).collect();
    let kept = parse_capture(&json!({ "pages": many }).to_string()).unwrap();
    assert_eq!(kept.pages.len(), 64);
    let parsed = parse_capture(&feed().to_string()).unwrap();
    let text = parsed.items[0].text(&IndexRules::default());
    assert_eq!(text.text(), "quantum chips link text");
}

#[test]
fn page_scripts_keep_to_the_shared_evaluator_rules() {
    let script = webkit_script(1_000, 7);
    assert!(crate::page_script::posts_its_result(&script));
    assert!(crate::page_script::posts_only_strings(&script));
    assert!(chromium_script(1_000, 7).contains(".next(1000, 7)"));
    for order in [Order::Pause, Order::Stop] {
        assert!(crate::page_script::posts_its_result(&order.webkit()));
        assert!(crate::page_script::posts_only_strings(&order.webkit()));
    }
    assert!(Order::Stop.webkit().contains("?.stop()"));
}

#[test]
fn the_key_is_made_once_and_a_broken_one_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let first = load_or_create_master_key(dir.path(), true).expect("a new key");
    let again = load_or_create_master_key(dir.path(), true).expect("the same key");
    assert_eq!(*first, *again);
    let secrets = SecretStore::for_instance(Some(dir.path()), true);
    assert!(secrets.set(host::KEY_ACCOUNT, "not a key"));
    assert!(load_or_create_master_key(dir.path(), true).is_none());
    assert_eq!(secrets.get(host::KEY_ACCOUNT).as_deref(), Some("not a key"));
}

#[test]
fn an_index_that_is_off_says_so_and_keeps_nothing() {
    let f = fixture(Settings::default());
    f.capture(&feed());
    assert_eq!(f.find("quantum"), Err(IndexStatus::Off));
    assert_eq!(f.app.history_index_status(), IndexStatus::Off);
    assert!(!f.dir.path().join(DB_FILE_NAME).exists());
}

#[test]
fn captures_rules_deletions_and_turning_off_reach_the_index() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let found = f.find("quantum").unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(f.find("link text").unwrap(), ["https://example.com/post"]);
    let mut blocked = on();
    blocked.history_full_text_block_rules = vec!["feed.example/ads/*".to_owned()];
    f.set(blocked);
    assert_eq!(
        f.find("quantum").unwrap(),
        ["https://feed.example/jane/status/123"]
    );
    until("the blocked row to go", || f.pages() == 2);
    f.capture(&feed());
    assert_eq!(f.find("savings").unwrap(), Vec::<String>::new());
    f.app.dispatch_quietly(Action::RemoveHistory {
        profile: f.profile.clone(),
        url: PAGE.to_owned(),
    });
    assert_eq!(f.find("quantum").unwrap(), Vec::<String>::new());
    f.capture(&feed());
    assert_eq!(f.find("timeline").unwrap(), Vec::<String>::new());
    let path = f.dir.path().join(DB_FILE_NAME);
    assert!(path.exists());
    f.set(Settings::default());
    until("the wipe", || !path.exists());
    assert_eq!(f.find("quantum"), Err(IndexStatus::Off));
}

#[test]
fn private_tabs_other_origins_and_unvisited_pages_are_refused() {
    let f = fixture(on());
    for (page, source) in [
        ("https://elsewhere.example/", "https://elsewhere.example/"),
        (
            "https://feed.example/never-visited",
            "https://feed.example/never-visited",
        ),
        ("ardia://settings", "ardia://settings"),
    ] {
        f.capture(&json!({
            "pages": [{ "url": page, "title": "T", "runs": [["planted words"]] }],
            "items": [{ "url": "https://feed.example/x", "source": source, "title": "T", "runs": [["planted words"]] }]
        }));
    }
    f.capture(&feed());
    until("the real capture", || f.pages() == 3);
    assert_eq!(f.find("planted").unwrap(), Vec::<String>::new());
    let private = ProfileId::incognito(&state::WindowId::new("w"), &f.profile);
    let hits = block_on(f.app.search_full_text_history(&private, "quantum", 5))
        .unwrap()
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn clearing_a_time_range_or_everything_waits_for_the_index() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let now = state::store::now_ms();
    let cleared =
        f.app
            .purge_history_index_range(&f.profile, Some(now - DAY_MS), now + DAY_MS, Vec::new());
    assert!(block_on(cleared));
    assert_eq!(f.pages(), 0);
    f.capture(&feed());
    until("a new capture", || f.pages() == 3);
    assert_eq!(f.purge(Purge::Everything), 3);
    assert_eq!(f.pages(), 0);
}

fn visited(url: &str, at: i64) -> state::history::HistoryEntry {
    state::history::HistoryEntry {
        url: url.to_owned(),
        title: String::new(),
        favicon: None,
        visits: 1,
        last_visit: at,
        visit_times: vec![at],
        earlier_visit: None,
    }
}

#[test]
fn only_a_page_the_engine_still_kept_counts_as_deleted_by_a_person() {
    let now = 1_000 * DAY_MS;
    let expired = now - 90 * DAY_MS;
    let history = History::from_entries(vec![
        visited("https://a.example/", now - DAY_MS),
        visited(
            "https://b.example/",
            now - 89 * DAY_MS - 23 * 60 * 60 * 1000,
        ),
        visited("https://c.example/", now - 91 * DAY_MS),
    ]);
    let all = [
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
        "https://d.example/",
    ];
    let (gone, unsure) = deleted_pages(Some(&history), &[], &all, expired);
    assert_eq!(gone, ["https://a.example/", "https://b.example/"]);
    assert_eq!(unsure, ["https://c.example/", "https://d.example/"]);
    let day = [(now - 2 * DAY_MS, now)];
    let (gone, _) = deleted_pages(Some(&history), &day, &[], expired);
    assert_eq!(gone, ["https://a.example/"]);
}

#[test]
fn an_engine_deletion_takes_the_page_and_the_posts_seen_on_it() {
    let f = fixture(on());
    let owner = || f.app.store().snapshot().engine_profile(&f.profile);
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let state = f.app.store().snapshot();
    let now = state::store::now_ms();
    f.app
        .purge_deleted_history_index(&state, owner(), false, &[], &[PAGE]);
    assert_eq!(f.pages(), 0);
    f.capture(&feed());
    until("a new capture", || f.pages() == 3);
    let visit = state.history_of(&f.profile).unwrap().get(PAGE).unwrap();
    let at = visit.last_visit;
    std::thread::sleep(Duration::from_millis(5));
    f.capture(&feed());
    f.app
        .purge_deleted_history_index(&state, owner(), false, &[(at - 1, at)], &[]);
    assert!(at <= now);
    assert_eq!(f.pages(), 0, "a later capture of a deleted visit goes too");
}

#[test]
fn captures_and_settings_changes_never_wait_for_each_other() {
    let f = fixture(on());
    let (done, finished) = std::sync::mpsc::channel();
    for capturing in [true, false] {
        let (app, heard, done) = (Arc::clone(&f.app), f.heard(), done.clone());
        let parsed = parse_capture(&feed().to_string()).unwrap();
        std::thread::spawn(move || {
            for round in 0..400 {
                if capturing {
                    app.index_capture(&heard, &parsed);
                } else {
                    app.sync_history_index_settings(&Settings {
                        history_full_text_retention_days: 30 + round % 2,
                        ..on()
                    });
                }
            }
            let _ = done.send(());
        });
    }
    for _ in 0..2 {
        finished
            .recv_timeout(Duration::from_secs(30))
            .expect("a capture and a settings change waited for each other");
    }
}

#[test]
fn a_capture_is_refused_once_its_page_was_deleted_or_its_tab_moved() {
    let f = fixture(on());
    until("the index", || {
        f.app.history_index_status() == IndexStatus::Ready
    });
    let parsed = parse_capture(&feed().to_string()).unwrap();
    let early = f.heard();
    f.purge(Purge::Urls {
        profile: f.app.store().snapshot().engine_profile(&f.profile),
        urls: vec![PAGE.to_owned()],
        since_ms: i64::MIN,
    });
    f.app.index_capture(&early, &parsed);
    let elsewhere = host::Heard {
        profile: ProfileId::from("another".to_owned()),
        ..f.heard()
    };
    f.app.index_capture(&elsewhere, &parsed);
    f.purge(Purge::Site {
        profile: None,
        domain: "nothing.example".to_owned(),
    });
    assert_eq!(f.pages(), 0);
    f.capture(&feed());
    until("a capture from after the visit", || f.pages() == 3);
}

#[test]
fn a_page_that_starts_asking_for_a_password_takes_back_what_it_gave() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let now = state::store::now_ms();
    f.capture(&json!({ "revoked": ["https://elsewhere.example/"], "since": 0 }));
    f.capture(&json!({ "revoked": [PAGE], "since": now + DAY_MS }));
    assert_eq!(f.pages(), 3, "only its own page, and only from this visit");
    let post = "https://feed.example/jane/status/123";
    f.capture(&json!({ "revoked": [post], "since": now - DAY_MS }));
    assert_eq!(f.pages(), 2, "an emptied post goes alone");
    f.capture(&json!({ "revoked": [PAGE], "since": now - DAY_MS }));
    assert_eq!(f.pages(), 0);
}

#[test]
fn a_full_queue_drops_text_and_never_a_take_back() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    f.app.history_index.lock().storing = true;
    let hear = |found: serde_json::Value| {
        f.app
            .store_history_capture(&f.tab, found.to_string(), f.heard().unchanged);
    };
    let text = |n: u32| json!({ "pages": [{ "url": PAGE, "title": "\"revoked\":[", "runs": [[format!("words {n}")]] }] });
    hear(text(0));
    hear(json!({ "pages": [], "items": [], "revoked": [PAGE], "since": 0 }));
    (1..40).for_each(|n| hear(text(n)));
    let waiting: Vec<bool> = f
        .app
        .history_index
        .lock()
        .captures
        .iter()
        .map(host::Heard::revokes)
        .collect();
    assert_eq!(
        waiting,
        [true, false, false, false, false, false, false, false]
    );
    f.app.history_index.lock().captures.truncate(1);
    f.app.history_index.lock().storing = false;
    hear(json!({}));
    until("the take-back", || f.pages() == 0);
}

#[test]
fn quitting_waits_for_deletions_and_owed_wipes() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    f.app.dispatch_quietly(Action::RemoveHistory {
        profile: f.profile.clone(),
        url: PAGE.to_owned(),
    });
    let soon = || Instant::now() + Duration::from_secs(20);
    assert_eq!(f.app.page_text_saved_by(soon()), Settled::of(true, true));
    let path = f.dir.path().join(DB_FILE_NAME);
    let key = load_or_create_master_key(f.dir.path(), true).unwrap();
    let saved = storage::full_text::FullTextStore::open_reader(&path, &key).unwrap();
    assert_eq!(saved.stats().unwrap().pages, 0);
    drop(saved);
    f.set(Settings::default());
    assert_eq!(f.app.page_text_saved_by(soon()), Settled::of(true, true));
    assert!(!path.exists());
}

#[test]
fn a_capture_from_before_turning_off_is_refused_after_turning_on_again() {
    let f = fixture(on());
    let parsed = parse_capture(&feed().to_string()).unwrap();
    let early = f.heard();
    f.set(Settings::default());
    f.set(on());
    until("the index", || {
        f.app.history_index_status() == IndexStatus::Ready
    });
    f.app.index_capture(&early, &parsed);
    assert_eq!(f.find("quantum").unwrap(), Vec::<String>::new());
    assert_eq!(f.pages(), 0);
    f.capture(&feed());
    until("a new capture", || f.pages() == 3);
}

#[test]
fn captures_are_stored_in_the_order_they_were_heard() {
    let f = fixture(on());
    until("the index", || {
        f.app.history_index_status() == IndexStatus::Ready
    });
    for round in 0..30 {
        for word in ["older", "newer"] {
            let found = json!({ "pages": [{ "url": PAGE, "title": "Home", "runs": [[format!("{word} {round}")]] }] });
            f.app
                .store_history_capture(&f.tab, found.to_string(), f.heard().unchanged);
        }
        let wanted = format!("newer {round}");
        until("the newest capture", || {
            f.find(&wanted).is_ok_and(|found| found == [PAGE])
        });
        assert_eq!(f.find("older").unwrap(), Vec::<String>::new());
    }
}

#[test]
fn a_deletion_before_the_first_sync_or_with_a_lost_key_still_deletes() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let worker = match std::mem::take(&mut f.app.history_index.lock().stage) {
        Stage::Ready(worker) => worker,
        _ => panic!("the index is ready"),
    };
    worker.flush();
    worker.stop();
    let site = Purge::Site {
        profile: None,
        domain: "feed.example".to_owned(),
    };
    assert_eq!(f.purge(site), 3, "a deletion opens an index not synced yet");
    let secrets = SecretStore::for_instance(Some(f.dir.path()), true);
    assert!(secrets.set(host::KEY_ACCOUNT, "unreadable"));
    f.app.history_index.lock().stage = Stage::Failed(IndexStatus::KeyUnavailable, Instant::now());
    let path = f.dir.path().join(DB_FILE_NAME);
    assert_eq!(f.purge(Purge::Profile("any".to_owned())), 0);
    assert!(!path.exists(), "success is only said once the file is gone");
}

#[test]
fn a_person_can_retry_a_locked_key_at_once() {
    let f = fixture(on());
    until("the index", || {
        f.app.history_index_status() == IndexStatus::Ready
    });
    f.app.history_index.lock().stage = Stage::Failed(IndexStatus::KeyUnavailable, Instant::now());
    assert_eq!(
        block_on(f.app.history_index_stats()).unwrap(),
        Err(IndexStatus::KeyUnavailable)
    );
    assert!(block_on(f.app.retry_history_index()).unwrap().is_ok());
}

#[test]
fn deleting_one_page_never_costs_the_rest_when_the_key_is_locked() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let secrets = SecretStore::for_instance(Some(f.dir.path()), true);
    let key = secrets.get(host::KEY_ACCOUNT).unwrap();
    assert!(secrets.set(host::KEY_ACCOUNT, "unreadable"));
    f.app.history_index.lock().stage = Stage::Failed(IndexStatus::KeyUnavailable, Instant::now());
    let one = || Purge::Urls {
        profile: f.app.store().snapshot().engine_profile(&f.profile),
        urls: vec!["https://feed.example/ads/1".to_owned()],
        since_ms: i64::MIN,
    };
    let refused = block_on(f.app.delete_history_index(one())).unwrap();
    assert_eq!(refused, Err(IndexStatus::KeyUnavailable));
    assert!(secrets.set(host::KEY_ACCOUNT, &key));
    assert_eq!(block_on(f.app.delete_history_index(one())).unwrap(), Ok(1));
    assert_eq!(f.pages(), 2);
}

#[test]
fn a_stored_page_moves_the_revision() {
    let f = fixture(on());
    until("the index", || {
        f.app.history_index_status() == IndexStatus::Ready
    });
    let seen = f.app.history_index_revision();
    f.capture(&feed());
    until("the storing to be told", || {
        f.app.history_index_revision() > seen
    });
}

#[test]
fn every_change_to_what_is_stored_moves_the_revision() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    let seen = f.app.history_index_revision();
    let mut blocked = on();
    blocked.history_full_text_block_rules = vec!["feed.example/ads/*".to_owned()];
    f.set(blocked);
    until("the blocked row to go", || f.pages() == 2);
    until("the removal to be told", || {
        f.app.history_index_revision() >= seen + 2
    });
    let told = f.app.history_index_revision();
    f.purge(Purge::Everything);
    assert!(f.app.history_index_revision() > told);
}

#[test]
fn a_deletion_while_the_index_opens_is_not_forgotten() {
    let f = fixture(on());
    f.capture(&feed());
    until("the capture", || f.pages() == 3);
    f.app.history_index.lock().stage = Stage::Opening;
    let waiting = f.app.purge_history_index(Purge::Everything);
    f.app.open_history_index();
    assert_eq!(block_on(waiting).unwrap(), Ok(3));
    assert_eq!(f.pages(), 0);
}

#[test]
fn a_shown_page_is_followed_and_a_hidden_one_is_left_alone() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = crate::tab_lifecycle::tests::World::new(1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE_NAME);
    let worker = open_worker(
        path,
        dir.path(),
        true,
        IndexPolicy::default(),
        std::sync::Weak::new(),
    )
    .unwrap();
    let pages = || {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        worker.stats(tx);
        rx.recv().unwrap().unwrap().pages
    };
    let url = world.app.store().snapshot().tabs[&world.front].url.clone();
    world
        .app
        .record_visit(&world.front, "Front", Some(&url), None);
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let here = Arc::new(AtomicBool::new(true));
    let answering = Arc::clone(&here);
    let (log, answer) = (
        Arc::clone(&asked),
        json!({ "pages": [{ "url": url, "title": "Front", "runs": [["shown words"]] }] }),
    );
    world
        .engine
        .set_devtools_handler("Runtime.evaluate", move |tab, params| {
            let code = params["expression"].as_str().unwrap_or_default();
            if !code.contains("ardia.historyIndex") {
                return Ok(json!({}));
            }
            log.lock().push((tab, params.clone()));
            if answering.load(Ordering::SeqCst) {
                Ok(json!({ "result": { "value": answer.to_string() } }))
            } else {
                Err(engine::EngineError::failed("the page went away"))
            }
        });
    world.app.dispatch_quietly(Action::UpdateSettings {
        patch: state::settings::SettingsPatch(vec![("historyFullTextEnabled".into(), json!(true))]),
        from_sync: false,
    });
    world.pump();
    world.app.history_index.lock().stage = Stage::Ready(Arc::clone(&worker));
    world.app.follow_shown_history_pages();
    until("the followed capture", || {
        world.app.poll_parked();
        world.pump();
        pages() == 1
    });
    here.store(false, Ordering::SeqCst);
    until("the follow to end", || {
        world.app.poll_parked();
        world.pump();
        world.app.history_index.lock().follows.is_empty()
    });
    let front = world.engine_tab(&world.front);
    for (tab, params) in asked.lock().iter() {
        assert_eq!(*tab, front, "only the shown page is read");
        assert_eq!(params["awaitPromise"], true);
        assert!(params["contextId"].is_i64());
    }
}
