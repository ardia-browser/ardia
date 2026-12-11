use std::sync::Arc;
use std::time::Duration;

use ardia_engine::mock::MockCall;
use ardia_engine::{EngineEvent, GlobalCommand, MockBrowserEngine};
use ardia_state::windows::WindowKind;
use ardia_state::{Action, TabId};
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

    fn shows(&self, cx: &mut TestAppContext, selector: &'static str) -> bool {
        let mut visual = VisualTestContext::from_window(self.handle, cx);
        visual.run_until_parked();
        visual.debug_bounds(selector).is_some()
    }

    fn press(&self, cx: &mut TestAppContext, selector: &'static str) {
        motion_clock::advance(Duration::from_millis(1500));
        cx.executor().advance_clock(Duration::from_millis(200));
        settle(&self.app, cx);
        let mut visual = VisualTestContext::from_window(self.handle, cx);
        visual.run_until_parked();
        let bounds = visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is on screen in Little Ardia"));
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
