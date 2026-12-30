use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use state::{Action, ProfileId, windows::WindowKind};

use super::WebKitNavigation;
use crate::coordinator::tests::{plain_app, unstarted_app_with};

const URL: &str = "https://stream.example/watch";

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

#[test]
fn webkit_visits_wait_for_their_unloaded_profile_without_reviving_cleared_history() {
    use engine::{BrowserEngine, mock_gate::HeldKind};

    let _scope = crate::control_scope::ControlScope::isolated();
    for clear in [false, true] {
        let (app, engine) = plain_app();
        let window = app.store().snapshot().window_order[0].clone();
        let profile = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .unwrap();
        let tab = app
            .dispatch_action(Action::NewTab {
                window,
                tab: state::NewTab {
                    profile: Some(profile.clone()),
                    background: true,
                    ..Default::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        app.pump();
        assert_eq!(app.store().snapshot().tabs[&tab].profile_id, profile);
        let loaded = app.resolve_profile(&profile).unwrap();
        let dir = app.service_profile_dir(&profile).unwrap();
        let expected_dir = dir.clone();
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
        app.webkit_document_committed(&tab);
        let nav = navigation(URL, "Live");
        app.note_webkit_visit(&tab, &nav, false);
        app.note_webkit_visit(&tab, &nav, true);
        let at = app
            .store()
            .snapshot()
            .history_of(&profile)
            .unwrap()
            .get(URL)
            .unwrap()
            .last_visit;
        assert!(pages.lock().is_empty());
        if clear {
            app.dispatch_action(Action::ClearHistory {
                profile: profile.clone(),
                since: None,
                until: at,
            })
            .unwrap();
        }
        engine.gate().stop_holding();
        assert_eq!(engine.gate().release_all(), 1);
        app.poll_parked();
        assert_eq!(
            app.service_profile_dir(&profile).as_deref(),
            Some(expected_dir.as_str())
        );
        let expected = (!clear).then(|| json!({"u": URL, "t": "Live", "v": [at]}));
        assert_eq!(pages.lock().as_slice(), expected.as_slice());
    }
}
