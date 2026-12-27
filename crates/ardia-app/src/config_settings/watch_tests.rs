use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_engine::{BrowserEngine, MockBrowserEngine};
use ardia_state::Action;
use ardia_state::ids::IdGen;
use ardia_state::settings::SettingsPatch;
use serde_json::{Value, json};

use crate::coordinator::{AppCoordinator, CoordinatorConfig};

fn pump(app: &AppCoordinator) {
    for _ in 0..12 {
        if app.pump().rounds == 0 && app.poll_parked() == 0 {
            break;
        }
    }
}

fn until(app: &AppCoordinator, what: &str, done: impl Fn(&AppCoordinator) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done(app) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        pump(app);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn config_settings_apply_at_start_win_when_the_file_changes_and_report_problems() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let data = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(data.join("config")).unwrap();
    let write =
        |doc: Value| std::fs::write(data.join("config/config.json"), doc.to_string()).unwrap();
    write(json!({ "settings": { "warnBeforeQuitting": true, "nope": 1 } }));
    let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
        "config-settings",
    )));
    let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
    let app = AppCoordinator::new(
        store,
        engine,
        CoordinatorConfig {
            data_dir: Some(data.clone()),
            scratch: true,
            ..CoordinatorConfig::default()
        },
    );
    app.set_waker(|| {});
    app.start();
    assert!(!app.store().snapshot().settings.warn_before_quitting);
    let theme = crate::config_theme::wired(&app, data.join("config"));
    theme.reconcile();
    until(&app, "the file's setting", |a| {
        a.store().snapshot().settings.warn_before_quitting
    });
    assert!(
        theme
            .problems()
            .contains(&"config.json: nope isn't a setting".to_owned()),
        "{:?}",
        theme.problems()
    );
    theme.watch();
    std::thread::sleep(Duration::from_millis(300));
    app.dispatch_action(Action::UpdateSettings {
        patch: SettingsPatch::new().set("warnBeforeQuitting", false),
        from_sync: false,
    })
    .unwrap();
    pump(&app);
    std::fs::write(data.join("config/hooks.json"), "{}").unwrap();
    theme.reconcile();
    pump(&app);
    std::thread::sleep(Duration::from_millis(500));
    pump(&app);
    assert!(
        !app.store().snapshot().settings.warn_before_quitting,
        "your own change holds until the file changes"
    );
    write(json!({ "settings": { "warnBeforeQuitting": true, "tabLayout": "top" } }));
    theme.reconcile();
    until(&app, "the edited file to apply", |a| {
        let s = a.store().snapshot();
        s.settings.warn_before_quitting && s.settings.get("tabLayout") == Some(json!("top"))
    });
    assert!(theme.problems().is_empty(), "{:?}", theme.problems());
    app.dispatch_action(Action::UpdateSettings {
        patch: SettingsPatch::new().set("warnBeforeQuitting", false),
        from_sync: false,
    })
    .unwrap();
    pump(&app);
    write(json!({ "settings": { "warnBeforeQuitting": true } }));
    theme.reconcile();
    write(json!({ "settings": { "warnBeforeQuitting": false } }));
    theme.reconcile();
    pump(&app);
    assert!(
        !app.store().snapshot().settings.warn_before_quitting,
        "the file's newest settings win over an older apply still waiting to run"
    );
    theme.stop();
}

#[test]
fn the_files_search_engine_must_be_one_the_last_active_profile_has() {
    for own in [false, true] {
        let _scope = crate::control_scope::ControlScope::isolated();
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(data.join("config")).unwrap();
        let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
            "config-engine",
        )));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine,
            CoordinatorConfig {
                data_dir: Some(data.clone()),
                scratch: true,
                ..CoordinatorConfig::default()
            },
        );
        app.set_waker(|| {});
        app.start();

        let personal = app.store().snapshot().last_active_profile();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .unwrap();

        let owner = if own { &personal } else { &work };
        app.dispatch_action(Action::UpdateSettings {
            patch: SettingsPatch::new().set(
                "extensionSearchEngines",
                json!([{
                    "profile": owner.as_str(), "extensionId": "aaa", "extensionName": "Finder",
                    "name": "Finder", "keyword": "find",
                    "url": "https://find.example/?q=%s", "isDefault": false,
                }]),
            ),
            from_sync: false,
        })
        .unwrap();
        pump(&app);

        let doc = json!({ "settings": {
            "searchEngine": "extension:aaa", "warnBeforeQuitting": true,
        } });
        std::fs::write(data.join("config/config.json"), doc.to_string()).unwrap();

        let theme = crate::config_theme::wired(&app, data.join("config"));
        theme.reconcile();
        until(&app, "the file to apply", |a| {
            a.store().snapshot().settings.warn_before_quitting
        });

        let chosen = app.store().snapshot().settings.search_engine.clone();
        assert_eq!(chosen == "extension:aaa", own, "{chosen}");
        assert_eq!(theme.problems().is_empty(), own, "{:?}", theme.problems());

        let reported = theme.problems();
        let window = app.store().snapshot().window_order[0].clone();
        app.dispatch_action(Action::SwitchProfile {
            window,
            profile: work.clone(),
        })
        .unwrap();
        pump(&app);
        assert_eq!(app.store().snapshot().last_active_profile(), work);

        theme.reconcile();
        pump(&app);
        assert_eq!(theme.problems(), reported);
        assert_eq!(app.store().snapshot().settings.search_engine, chosen);
        theme.stop();
    }
}

#[test]
fn an_applied_search_engine_brings_no_warning_when_the_profile_it_was_read_for_is_deleted() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let dir = tempfile::tempdir().unwrap();
    let data = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(data.join("config")).unwrap();
    let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
        "config-engine-deleted",
    )));
    let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
    let app = AppCoordinator::new(
        store,
        engine,
        CoordinatorConfig {
            data_dir: Some(data.clone()),
            scratch: true,
            ..CoordinatorConfig::default()
        },
    );
    app.set_waker(|| {});
    app.start();

    let personal = app.store().snapshot().last_active_profile();
    let work = app
        .dispatch_action(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap()
        .profile
        .unwrap();
    let record = |owner: &ardia_state::ProfileId| {
        json!({
            "profile": owner.as_str(), "extensionId": "aaa", "extensionName": "Finder",
            "name": "Finder", "keyword": "find",
            "url": "https://find.example/?q=%s", "isDefault": false,
        })
    };
    app.dispatch_action(Action::UpdateSettings {
        patch: SettingsPatch::new().set(
            "extensionSearchEngines",
            json!([record(&personal), record(&work)]),
        ),
        from_sync: false,
    })
    .unwrap();
    pump(&app);

    let doc = json!({ "settings": { "searchEngine": "extension:aaa" } });
    std::fs::write(data.join("config/config.json"), doc.to_string()).unwrap();
    let theme = crate::config_theme::wired(&app, data.join("config"));
    theme.reconcile();
    until(&app, "the file to apply", |a| {
        a.store().snapshot().settings.search_engine == "extension:aaa"
    });

    let window = app.store().snapshot().window_order[0].clone();
    app.dispatch_action(Action::SwitchProfile {
        window,
        profile: work.clone(),
    })
    .unwrap();
    app.dispatch_action(Action::DeleteProfile { profile: personal })
        .unwrap();
    app.dispatch_action(Action::UpdateSettings {
        patch: SettingsPatch::new().set("searchEngine", json!("kagi")),
        from_sync: false,
    })
    .unwrap();
    pump(&app);
    assert_eq!(app.store().snapshot().last_active_profile(), work);

    theme.reconcile();
    pump(&app);
    assert_eq!(theme.problems(), Vec::<String>::new());
    assert_eq!(app.store().snapshot().settings.search_engine, "kagi");
    theme.stop();
}
