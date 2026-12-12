use std::sync::Arc;
use std::time::Duration;

use ardia_engine::mock::MockCall;
use ardia_engine::{BlockedPopup, EngineEvent, GlobalCommand, MockBrowserEngine, TabCommand};
use ardia_state::windows::{Popover, WindowKind};
use ardia_state::{Action, TabId, WindowId};
use ardia_ui::sidebar::motion_clock;
use ardia_ui::{OpenWindowTarget, UiHost};
use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};
use serde_json::json;

use crate::AppCoordinator;

struct SteppedMotion;

impl SteppedMotion {
    fn start() -> SteppedMotion {
        motion_clock::step_by_hand();
        SteppedMotion
    }
}

impl Drop for SteppedMotion {
    fn drop(&mut self) {
        motion_clock::run_freely();
    }
}

struct Little {
    app: Arc<AppCoordinator>,
    engine: Arc<MockBrowserEngine>,
    main: WindowId,
    little: WindowId,
    tab: TabId,
    handle: AnyWindowHandle,
}

fn settle(app: &AppCoordinator, cx: &mut TestAppContext) {
    for _ in 0..3 {
        app.pump();
        cx.run_until_parked();
    }
}

impl Little {
    fn open(cx: &mut TestAppContext) -> Little {
        cx.update(ardia_ui::bind_global_keybindings);
        let store = Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("little-prompts"),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        let shared: Arc<dyn ardia_engine::BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(
            store,
            shared,
            crate::CoordinatorConfig {
                background: true,
                scratch: true,
                ..crate::CoordinatorConfig::default()
            },
        );
        app.start();
        app.pump();
        let main = app.focused_window().expect("a browser window");
        let little = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::LittleArdia,
                profile: None,
                url: Some("https://news.example/story".into()),
                frame: None,
            })
            .expect("a Little Ardia window")
            .window
            .expect("its id");
        let host: Arc<dyn UiHost> = app.clone();
        let handle = cx
            .update(|cx| {
                ardia_ui::open_little_ardia_window(
                    host,
                    OpenWindowTarget {
                        window_id: little.clone(),
                        ..OpenWindowTarget::default()
                    },
                    cx,
                )
            })
            .expect("Little Ardia opens");
        settle(&app, cx);
        let tab = app
            .store()
            .snapshot()
            .active_tab(little.as_str())
            .map(|tab| tab.id.clone())
            .expect("Little Ardia's tab");
        Little {
            app,
            engine,
            main,
            little,
            tab,
            handle,
        }
    }

    fn link_asks(&self, cx: &mut TestAppContext, id: &str) {
        let page = self.app.engine_tab(&self.tab).expect("the tab has a page");
        self.engine.emit(EngineEvent::ExternalAppRequest {
            tab: page,
            request: json!({ "id": id, "app": "Music", "title": "Open Music?" }),
        });
        settle(&self.app, cx);
    }

    fn popup_is_blocked(&self, cx: &mut TestAppContext, id: &str) {
        let page = self.app.engine_tab(&self.tab).expect("the tab has a page");
        self.engine.emit(EngineEvent::PopupBlocked {
            tab: page,
            popup: BlockedPopup {
                id: id.into(),
                url: "https://news.example/share".into(),
                origin: "https://news.example".into(),
            },
        });
        settle(&self.app, cx);
    }

    fn document_commits(&self, cx: &mut TestAppContext) {
        let page = self.app.engine_tab(&self.tab).expect("the tab has a page");
        self.engine
            .emit(EngineEvent::DocumentCommitted { tab: page });
        settle(&self.app, cx);
    }

    fn popups_open(&self) -> bool {
        self.app
            .store()
            .snapshot()
            .window(self.little.as_str())
            .is_some_and(|w| w.chrome.popover == Some(Popover::BlockedPopups))
    }

    fn opened_popup(&self, id: &str) -> Option<bool> {
        self.engine.calls().into_iter().find_map(|call| match call {
            MockCall::Tab(_, TabCommand::OpenBlockedPopup { popup_id, always })
                if popup_id == id =>
            {
                Some(always)
            }
            _ => None,
        })
    }

    fn open_browser_window(&self, cx: &mut TestAppContext) -> AnyWindowHandle {
        let host: Arc<dyn UiHost> = self.app.clone();
        let handle = cx
            .update(|cx| {
                ardia_ui::open_browser_window(
                    host,
                    OpenWindowTarget {
                        window_id: self.main.clone(),
                        ..OpenWindowTarget::default()
                    },
                    cx,
                )
            })
            .expect("the browser window opens");
        settle(&self.app, cx);
        handle
    }

    fn shows(&self, cx: &mut TestAppContext, selector: &'static str) -> bool {
        self.shows_in(cx, self.handle, selector)
    }

    fn shows_in(
        &self,
        cx: &mut TestAppContext,
        handle: AnyWindowHandle,
        selector: &'static str,
    ) -> bool {
        let mut visual = VisualTestContext::from_window(handle, cx);
        visual.run_until_parked();
        visual.debug_bounds(selector).is_some()
    }

    fn press(&self, cx: &mut TestAppContext, selector: &'static str) {
        self.press_in(cx, self.handle, selector);
    }

    fn press_in(&self, cx: &mut TestAppContext, handle: AnyWindowHandle, selector: &'static str) {
        motion_clock::advance(Duration::from_millis(1500));
        cx.executor().advance_clock(Duration::from_millis(200));
        settle(&self.app, cx);
        let mut visual = VisualTestContext::from_window(handle, cx);
        visual.run_until_parked();
        let bounds = visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is on screen"));
        visual.simulate_click(bounds.center(), gpui::Modifiers::none());
        visual.run_until_parked();
        settle(&self.app, cx);
    }

    fn resolved(&self, id: &str) -> Option<(bool, bool)> {
        self.engine.calls().into_iter().find_map(|call| match call {
            MockCall::Global(GlobalCommand::ResolveExternalApp {
                request_id,
                open,
                remember,
            }) if request_id == id => Some((open, remember)),
            _ => None,
        })
    }
}

#[gpui::test]
fn an_app_link_clicked_in_little_ardia_asks_there_and_cancel_and_open_answer_it(
    cx: &mut TestAppContext,
) {
    let _motion = SteppedMotion::start();
    let little = Little::open(cx);
    assert!(!little.shows(cx, "site-external-app-prompt"));

    little.link_asks(cx, "x-cancel");
    assert!(
        little.shows(cx, "site-external-app-prompt"),
        "the Open in app prompt shows in the Little Ardia window that asked"
    );
    little.press(cx, "external-app-cancel");
    assert_eq!(little.resolved("x-cancel"), Some((false, false)));
    assert!(
        !little.shows(cx, "site-external-app-prompt"),
        "Cancel closes the prompt"
    );

    little.link_asks(cx, "x-open");
    assert!(little.shows(cx, "site-external-app-prompt"));
    little.press(cx, "external-app-open");
    assert_eq!(little.resolved("x-open"), Some((true, false)));
    assert!(
        !little.shows(cx, "site-external-app-prompt"),
        "Open closes the prompt"
    );
}

#[gpui::test]
fn an_ask_left_open_when_little_ardia_hands_its_tab_over_waits_in_the_browser_window(
    cx: &mut TestAppContext,
) {
    let _motion = SteppedMotion::start();
    let little = Little::open(cx);
    let browser = little.open_browser_window(cx);
    little.link_asks(cx, "x-handed");
    assert!(little.shows(cx, "site-external-app-prompt"));
    assert!(!little.shows_in(cx, browser, "site-external-app-prompt"));

    little
        .app
        .dispatch_action(Action::PromoteLittleArdia {
            window: little.little.clone(),
        })
        .expect("the tab opens in Ardia");
    settle(&little.app, cx);
    let state = little.app.store().snapshot();
    assert!(state.window(little.little.as_str()).is_none());
    assert_eq!(
        state
            .tab(little.tab.as_str())
            .map(|tab| tab.window_id.clone()),
        Some(little.main.clone())
    );
    assert!(
        little.shows_in(cx, browser, "site-external-app-prompt"),
        "the unanswered ask goes with the tab"
    );
    assert_eq!(little.resolved("x-handed"), None);
    little.press_in(cx, browser, "external-app-cancel");
    assert_eq!(little.resolved("x-handed"), Some((false, false)));
    assert!(!little.shows_in(cx, browser, "site-external-app-prompt"));
}

#[gpui::test]
fn escape_from_the_page_keeps_little_ardia_open_while_its_ask_waits(cx: &mut TestAppContext) {
    let _motion = SteppedMotion::start();
    let little = Little::open(cx);
    little.link_asks(cx, "x-escape");
    assert!(little.shows(cx, "site-external-app-prompt"));

    assert!(
        !little
            .app
            .handle_unclaimed_escape_in_window(little.little.clone()),
        "the page's unclaimed Escape leaves the waiting ask alone"
    );
    settle(&little.app, cx);
    assert!(
        little
            .app
            .store()
            .snapshot()
            .window(little.little.as_str())
            .is_some(),
        "Little Ardia stays open with its ask"
    );
    assert!(little.shows(cx, "site-external-app-prompt"));
    assert_eq!(little.resolved("x-escape"), None);

    little.press(cx, "external-app-cancel");
    assert_eq!(little.resolved("x-escape"), Some((false, false)));
    assert!(
        little
            .app
            .handle_unclaimed_escape_in_window(little.little.clone())
    );
    settle(&little.app, cx);
    assert!(
        little
            .app
            .store()
            .snapshot()
            .window(little.little.as_str())
            .is_none(),
        "with the ask answered, the page's Escape closes Little Ardia again"
    );
}

#[gpui::test]
fn the_pages_escape_closes_little_ardia_once_back_hides_its_ask_behind_a_new_tab(
    cx: &mut TestAppContext,
) {
    let _motion = SteppedMotion::start();
    let little = Little::open(cx);
    little.link_asks(cx, "x-hidden");
    assert!(little.shows(cx, "site-external-app-prompt"));

    little
        .app
        .bridge
        .lock()
        .back_to_new_tab
        .insert(little.tab.clone());
    UiHost::go_back(little.app.as_ref(), little.tab.clone());
    settle(&little.app, cx);
    assert!(
        UiHost::new_tab_shown(little.app.as_ref(), &little.tab),
        "Back shows the blank tab over the page"
    );
    assert!(
        !little.shows(cx, "site-external-app-prompt"),
        "the blank tab hides the ask"
    );

    assert!(
        little
            .app
            .handle_unclaimed_escape_in_window(little.little.clone()),
        "with no ask on screen, the page's Escape closes Little Ardia"
    );
    settle(&little.app, cx);
    assert!(
        little
            .app
            .store()
            .snapshot()
            .window(little.little.as_str())
            .is_none()
    );
}

#[gpui::test]
fn a_pop_up_blocked_in_little_ardia_lists_there_and_only_once_opens_it_and_closes_the_list(
    cx: &mut TestAppContext,
) {
    let _motion = SteppedMotion::start();
    let little = Little::open(cx);
    assert!(!little.shows(cx, "site-blocked-popups"));

    little.popup_is_blocked(cx, "p-once");
    assert!(little.popups_open());
    assert!(
        little.shows(cx, "site-blocked-popups"),
        "the blocked pop-ups list shows in the Little Ardia window that blocked it"
    );
    little.press(cx, "popups-once");
    assert_eq!(little.opened_popup("p-once"), Some(false));
    assert!(!little.popups_open(), "answering closes the list");
    assert!(!little.shows(cx, "site-blocked-popups"));

    little.popup_is_blocked(cx, "p-kept");
    assert!(little.popups_open());
    assert!(
        little
            .app
            .handle_unclaimed_escape_in_window(little.little.clone())
    );
    settle(&little.app, cx);
    assert!(!little.popups_open(), "the page's Escape closes the list");
    little.popup_is_blocked(cx, "p-same-page");
    assert!(!little.popups_open(), "the same page does not ask again");
    little.document_commits(cx);
    little.popup_is_blocked(cx, "p-again");
    assert!(
        little.shows(cx, "site-blocked-popups"),
        "a reload forgets the pop-ups of the page it left and asks again"
    );
    little.press(cx, "popups-deny");
    assert!(!little.popups_open());

    little
        .engine
        .set_service_handler("ac_site_settings_get", |_, _| {
            Ok(json!({ "settings": { "popups": { "value": "block", "isDefault": false } } }))
        });
    little.popup_is_blocked(cx, "p-denied");
    assert!(
        !little.popups_open(),
        "a site whose pop-ups are always denied is not asked about again"
    );

    little.document_commits(cx);
    little
        .engine
        .set_service_handler("ac_site_settings_get", |_, _| Ok(json!({})));
    little
        .engine
        .gate()
        .hold_services(&["ac_site_settings_get"]);
    little.popup_is_blocked(cx, "p-left-behind");
    little.document_commits(cx);
    little.engine.gate().release_all();
    settle(&little.app, cx);
    assert!(
        !little.popups_open(),
        "a reply that lands after the page moved on opens no empty list"
    );
}
