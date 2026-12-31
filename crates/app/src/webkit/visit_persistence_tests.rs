use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use parking_lot::Mutex;
use serde_json::{Value, json};
use state::{Action, ProfileId, windows::WindowKind};

use super::WebKitNavigation;
use crate::coordinator::AppCoordinator;
use crate::coordinator::tests::{plain_app, unstarted_app_with};

const URL: &str = "https://stream.example/watch";
const START: i64 = 1_795_000_000_000;

fn navigation(url: &str, title: &str) -> WebKitNavigation {
    WebKitNavigation {
        url: url.into(),
        committed_url: url.into(),
        title: title.into(),
        ..Default::default()
    }
}

#[test]
fn webkit_visits_survive_a_fresh_store_and_engine_history_query() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let profile = ProfileId::default_profile();
    let (app, engine) = plain_app();
    let tab = app.active_tab().unwrap();
    let dir = app.service_profile_dir(&profile).unwrap();
    let pages = Arc::new(Mutex::new(Vec::<Value>::new()));
    let written = pages.clone();
    engine.set_service_handler("ac_history_add", move |path, args| {
        assert_eq!(path, dir);
        assert_eq!(args["localVisit"], true);
        assert_eq!(args["pages"].as_array().unwrap().len(), 1);
        written.lock().push(args["pages"][0].clone());
        Ok(json!({"added": 1}))
    });
    app.note_webkit_visit(&tab, &navigation(URL, "Live"), false);
    let at = app
        .store()
        .snapshot()
        .history_of(&profile)
        .unwrap()
        .get(URL)
        .unwrap()
        .last_visit;
    app.note_webkit_visit(&tab, &navigation(URL, "Live again"), true);
    app.webkit_icons(&tab, vec!["https://stream.example/icon".into()]);
    app.forget_webkit_page(&tab);
    assert_eq!(*pages.lock(), [json!({"u": URL, "t": "Live", "v": [at]})]);
    drop(app);

    let (fresh, engine) = unstarted_app_with("restart", Default::default());
    engine.set_service_handler("ac_history_query", move |_, _| {
        Ok(json!({"entries": *pages.lock()}))
    });
    fresh.start();
    fresh.pump();
    let snapshot = fresh.store().snapshot();
    let page = snapshot.history_of(&profile).unwrap().get(URL).unwrap();
    assert_eq!(page.visits, 1);
    assert_eq!(page.visit_times, [at]);
    assert_eq!(page.title, "Live");
}

#[test]
fn only_new_public_committed_webkit_visits_reach_the_engine() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (app, engine) = plain_app();
    let public = app.active_tab().unwrap();
    app.dispatch_quietly(Action::OpenWindow {
        kind: WindowKind::Incognito,
        profile: None,
        url: Some(URL.into()),
        frame: None,
    });
    app.pump();
    let snapshot = app.store().snapshot();
    let private = snapshot
        .tabs
        .values()
        .find(|tab| tab.is_incognito())
        .unwrap()
        .id
        .clone();
    let writes = Arc::new(Mutex::new(Vec::<String>::new()));
    let sent = writes.clone();
    engine.set_service_handler("ac_history_add", move |_, args| {
        sent.lock()
            .push(args["pages"][0]["u"].as_str().unwrap().into());
        Ok(json!({"added": 1}))
    });
    app.record_visit(&public, "Chromium", Some("https://chromium.example/"), None);
    assert!(writes.lock().is_empty());
    for tab in [&private, &public] {
        for committed in [false, true] {
            for url in ["about:blank", URL] {
                for title in ["", "Live"] {
                    app.webkit_document_committed(tab);
                    let mut nav = navigation(url, title);
                    if !committed {
                        nav.committed_url.clear();
                    }
                    app.note_webkit_visit(tab, &nav, false);
                    app.note_webkit_visit(tab, &nav, true);
                    let expected = tab == &public && committed && url == URL && !title.is_empty();
                    assert_eq!(writes.lock().len(), usize::from(expected));
                    writes.lock().clear();
                }
            }
        }
    }
    app.webkit_document_committed(&public);
    app.note_webkit_visit(&public, &navigation(URL, "Reload"), true);
    let next = "https://stream.example/next";
    app.note_webkit_visit(&public, &navigation(next, "Next"), true);
    assert_eq!(*writes.lock(), [URL, next]);
}

struct Unloaded {
    app: Arc<AppCoordinator>,
    engine: Arc<engine::MockBrowserEngine>,
    profile: ProfileId,
    tab: state::TabId,
    now: Arc<AtomicI64>,
    pages: Arc<Mutex<Vec<Value>>>,
}

impl Unloaded {
    fn new() -> Self {
        use engine::{BrowserEngine, mock_gate::HeldKind};

        let now = Arc::new(AtomicI64::new(START));
        let clock = now.clone();
        let store = state::BrowserStore::in_memory_with_clock(
            ui::mock::fresh_state(),
            state::ids::IdGen::with_launch("webkit-visits"),
            move || clock.load(Ordering::Relaxed),
        );
        let engine = Arc::new(engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(Arc::new(store), engine.clone(), Default::default());
        app.start();
        app.pump();
        let window = app.store().snapshot().window_order[0].clone();
        let create = Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        };
        let profile = app.dispatch_action(create).unwrap().profile.unwrap();
        let open = Action::NewTab {
            window,
            tab: state::NewTab {
                profile: Some(profile.clone()),
                background: true,
                ..Default::default()
            },
        };
        let tab = app.dispatch_action(open).unwrap().tab.unwrap();
        app.pump();
        assert_eq!(app.store().snapshot().tabs[&tab].profile_id, profile);
        let loaded = app.resolve_profile(&profile).unwrap();
        let dir = app.service_profile_dir(&profile).unwrap();
        engine.release_profile(loaded).unwrap();
        app.forget_engine_profile(loaded);
        assert!(app.service_profile_dir(&profile).is_none());
        engine
            .gate()
            .hold(|kind| matches!(kind, HeldKind::LoadProfile { .. }));
        let pages = Arc::new(Mutex::new(Vec::new()));
        let written = pages.clone();
        engine.set_service_handler("ac_history_add", move |path, args| {
            assert_eq!(path, dir);
            written.lock().push(args["pages"][0].clone());
            Ok(json!({"added": 1}))
        });
        Self {
            app,
            engine,
            profile,
            tab,
            now,
            pages,
        }
    }

    fn visit(&self, url: &str, at: i64) {
        self.now.store(at, Ordering::Relaxed);
        self.app.webkit_document_committed(&self.tab);
        let nav = navigation(url, "Live");
        self.app.note_webkit_visit(&self.tab, &nav, false);
        self.app.note_webkit_visit(&self.tab, &nav, true);
        assert!(self.pages.lock().is_empty());
    }

    fn load(&self) -> Vec<Value> {
        self.engine.gate().stop_holding();
        assert_eq!(self.engine.gate().release_all(), 1);
        self.app.poll_parked();
        assert!(self.app.service_profile_dir(&self.profile).is_some());
        std::mem::take(&mut *self.pages.lock())
    }
}

#[test]
fn every_visit_made_while_a_profile_loads_is_saved_even_when_its_row_forgets_the_time() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let kept = state::history::MAX_VISIT_TIMES as i64;
    let rising: Vec<i64> = (0..kept + 2).map(|step| START + step).collect();
    let mut clock_moved_back = vec![START];
    clock_moved_back.extend((0..kept).map(|step| START + 100 + step));
    clock_moved_back.push(START + 75);
    for times in [rising, clock_moved_back] {
        let world = Unloaded::new();
        for at in &times {
            world.visit(URL, *at);
        }
        let state = world.app.store().snapshot();
        let row = state.history_of(&world.profile).unwrap().get(URL).unwrap();
        assert!(
            times
                .iter()
                .any(|at| !row.visit_times.contains(at) && row.earlier_visit != Some(*at)),
            "the row no longer lists one of these visits"
        );
        let expected: Vec<Value> = times
            .iter()
            .map(|at| json!({"u": URL, "t": "Live", "v": [at]}))
            .collect();
        assert_eq!(world.load(), expected);
    }
}

#[test]
fn a_visit_outlives_a_profile_load_that_fails_and_is_saved_once_by_the_next() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = Unloaded::new();
    let other = "https://other.example/";
    world.visit(URL, START);
    let held = world.engine.gate().held();
    assert_eq!(held.len(), 1);
    assert!(world.engine.gate().cancel(held[0].id));
    world.app.poll_parked();
    assert!(world.app.service_profile_dir(&world.profile).is_none());
    world.visit(other, START + 5);
    let saved = |url: &str, at: i64| json!({"u": url, "t": "Live", "v": [at]});
    assert_eq!(world.load(), [saved(URL, START), saved(other, START + 5)]);
    world.app.save_waiting_visits(&world.profile);
    assert!(world.pages.lock().is_empty());
}

#[test]
fn only_a_delete_that_covers_a_waiting_visit_cancels_its_write() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let other = "https://other.example/";
    let at = START + 10;
    type Delete = fn(ProfileId) -> Action;
    let deletes: [(Delete, bool); 9] = [
        (
            |profile| Action::RemoveHistory {
                profile,
                url: URL.into(),
            },
            true,
        ),
        (
            |profile| Action::RemoveHistoryPages {
                profile,
                urls: vec![URL.into()],
            },
            true,
        ),
        (
            |profile| Action::DropHistoryPages {
                profile,
                urls: vec![URL.into()],
            },
            true,
        ),
        (
            |profile| Action::ClearHistory {
                profile,
                since: None,
                until: START + 10,
            },
            true,
        ),
        (
            |profile| Action::ClearHistory {
                profile,
                since: Some(START + 11),
                until: START + 20,
            },
            false,
        ),
        (
            |profile| Action::DropHistoryRanges {
                profile,
                ranges: None,
                wipe_cache: false,
            },
            true,
        ),
        (
            |profile| Action::DropHistoryRanges {
                profile,
                ranges: Some(vec![(START, START + 9), (START + 10, START + 10)]),
                wipe_cache: false,
            },
            true,
        ),
        (
            |profile| Action::DropHistoryRanges {
                profile,
                ranges: Some(vec![(START, START + 9)]),
                wipe_cache: false,
            },
            false,
        ),
        (
            |_| Action::ClearHistory {
                profile: ProfileId::default_profile(),
                since: None,
                until: START + 20,
            },
            false,
        ),
    ];
    for (case, (delete, cancels)) in deletes.into_iter().enumerate() {
        let world = Unloaded::new();
        world.visit(URL, at);
        let action = delete(world.profile.clone());
        world.app.dispatch_action(action).unwrap();
        world.visit(other, START + 30);
        let mut expected = vec![json!({"u": other, "t": "Live", "v": [START + 30]})];
        if !cancels {
            expected.insert(0, json!({"u": URL, "t": "Live", "v": [at]}));
        }
        assert_eq!(world.load(), expected, "delete {case}");
    }
}
