use std::sync::Arc;

use ardia_app::{AppCoordinator, CoordinatorConfig};
use ardia_engine::{BrowserEngine, MockBrowserEngine};
use ardia_state::actions::{Action, NewTab};
use ardia_state::ids::IdGen;
use ardia_state::persistence::session::{LoadOptions, SessionData};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, BrowserStore, WindowId};

struct Harness {
    app: Arc<AppCoordinator>,
}

impl Harness {
    fn new() -> Self {
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(
                SessionData::fresh(LoadOptions::default()),
                1_795_000_000_000,
            ),
            IdGen::with_launch("web-apps"),
        ));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, CoordinatorConfig::default());
        app.set_waker(|| {});
        app.start();
        let harness = Harness { app };
        harness.pump();
        harness
    }

    fn pump(&self) {
        for _ in 0..12 {
            self.app.poll_parked();
            if self.app.pump().rounds == 0 && self.app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn little_windows(&self) -> Vec<WindowId> {
        let state = self.app.store().snapshot();
        state
            .window_order
            .iter()
            .filter(|id| {
                state
                    .window(id.as_str())
                    .is_some_and(|w| w.kind == WindowKind::LittleArdia)
            })
            .cloned()
            .collect()
    }

    fn launch(&self, link: &str) {
        self.app.queue_urls([link.to_owned()]);
        self.pump();
    }

    fn urls_in(&self, window: &WindowId) -> Vec<String> {
        let state = self.app.store().snapshot();
        state
            .tabs
            .values()
            .filter(|tab| tab.window_id == *window)
            .map(|tab| tab.url.clone())
            .collect()
    }
}

#[test]
fn an_installed_app_opens_one_little_ardia_window_and_then_comes_back_to_it() {
    let h = Harness::new();
    let link = "ardia-app://open?url=https%3A%2F%2Fdocs.example%2Fhome&profile=";
    h.launch(link);
    let windows = h.little_windows();
    assert_eq!(windows.len(), 1);
    assert_eq!(h.urls_in(&windows[0]), vec!["https://docs.example/home"]);

    h.launch(link);
    assert_eq!(h.little_windows(), windows, "launching again reuses it");
    assert_eq!(h.urls_in(&windows[0]).len(), 1);

    h.launch("ardia-app://open?url=https%3A%2F%2Fother.example%2F");
    assert_eq!(h.little_windows().len(), 2, "another page is another app");
}

#[test]
fn a_closed_app_window_opens_again_on_the_next_launch() {
    let h = Harness::new();
    let link = "ardia-app://open?url=https%3A%2F%2Fdocs.example%2Fhome";
    h.launch(link);
    let first = h.little_windows();
    h.app
        .dispatch_action(Action::CloseWindow {
            window: first[0].clone(),
        })
        .unwrap();
    h.pump();
    assert!(h.little_windows().is_empty());
    h.launch(link);
    assert_eq!(h.little_windows().len(), 1);
}

#[test]
fn an_unknown_profile_falls_back_to_the_default_one() {
    let h = Harness::new();
    h.launch("ardia-app://open?url=https%3A%2F%2Fdocs.example%2F&profile=nobody");
    assert_eq!(h.little_windows().len(), 1);
}

#[test]
fn links_that_are_not_web_pages_open_nothing() {
    let h = Harness::new();
    for link in [
        "ardia-app://open?url=javascript%3Aalert(1)",
        "ardia-app://open?url=file%3A%2F%2F%2Fetc%2Fpasswd",
        "ardia-app://open?url=ardia%3A%2F%2Fsettings",
        "ardia-app://open",
        "ardia-app://nowhere?url=https%3A%2F%2Fdocs.example%2F",
    ] {
        h.launch(link);
        assert!(h.little_windows().is_empty(), "{link}");
    }
}

#[test]
fn installing_needs_a_web_page_in_a_window_of_the_installed_app() {
    let h = Harness::new();
    let state = h.app.store().snapshot();
    let window = state.window_order[0].clone();
    let tab = h
        .app
        .dispatch_action(Action::NewTab {
            window,
            tab: NewTab {
                url: Some("https://docs.example/".into()),
                ..NewTab::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    h.pump();
    h.app
        .dispatch_action(Action::ActivateTab { tab: tab.clone() })
        .unwrap();
    h.pump();
    let refused = h.app.run_command("installApp", None).unwrap_err();
    assert!(refused.contains("installed app"), "{refused}");

    h.app
        .dispatch_action(Action::Navigate {
            tab,
            input: "ardia://history".into(),
        })
        .unwrap();
    h.pump();
    let refused = h.app.run_command("installApp", None).unwrap_err();
    assert!(refused.contains("only web pages"), "{refused}");
}
