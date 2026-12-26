use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ardia_engine::mock::MockCall;
use ardia_engine::{MockBrowserEngine, TabCommand};
use ardia_state::commands::Command;
use ardia_state::model::{PageKind, TabPin};
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, NewTab, TabId, WindowId};
use ardia_ui::keybindings::RunCommand;
use ardia_ui::{OpenWindowTarget, UiHost};
use gpui::{AnyWindowHandle, TestAppContext};

use crate::coordinator::{AppCoordinator, LocalTask};

const PAGE: &str = "https://mail.example/";
const AT_ONCE: [&str; 3] = ["closeTab", "reload", "forceReload"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Row,
    TopApp,
    InFolder,
    Shared,
}

const KINDS: [Kind; 4] = [Kind::Row, Kind::TopApp, Kind::InFolder, Kind::Shared];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Key,
    Menu,
    App,
    Cli,
}

const WAYS: [Way; 4] = [Way::Key, Way::Menu, Way::App, Way::Cli];

struct Waiting {
    app: Arc<AppCoordinator>,
    engine: Arc<MockBrowserEngine>,
    handle: AnyWindowHandle,
    first: WindowId,
    second: WindowId,
    plain: TabId,
    page: TabId,
    copy: TabId,
    key: String,
    tasks: Rc<RefCell<Vec<LocalTask>>>,
}

impl Waiting {
    fn open(cx: &mut TestAppContext, kind: Kind) -> Waiting {
        cx.update(ardia_ui::bind_global_keybindings);
        let store = Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("waiting-switch"),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        engine.set_devtools_handler("Page.captureScreenshot", |_, _| {
            Ok(serde_json::json!({ "data": "AAAA" }))
        });
        let config = crate::CoordinatorConfig {
            scratch: true,
            ..crate::CoordinatorConfig::default()
        };
        let app = AppCoordinator::new(store, engine.clone(), config);
        app.start();
        app.pump();
        let act = |action| app.dispatch_action(action).expect("done");
        act(Action::UpdateSettings {
            patch: SettingsPatch::new().set("shareTabsAcrossWindows", kind == Kind::Shared),
            from_sync: false,
        });
        let first = app.focused_window().expect("a window");
        let opened = act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        });
        let second = opened.window.expect("a second window");
        let tab = |window: &WindowId, url: &str| {
            let tab = NewTab {
                url: Some(url.into()),
                ..NewTab::default()
            };
            let window = window.clone();
            act(Action::NewTab { window, tab }).tab.expect("a tab")
        };
        let page = tab(&first, PAGE);
        let pin = |pin| {
            act(Action::SetPin {
                tab: page.clone(),
                pin: Some(pin),
            })
        };
        match kind {
            Kind::Row => drop(pin(TabPin::Row)),
            Kind::TopApp => drop(pin(TabPin::TILE)),
            Kind::InFolder => drop(act(Action::GroupTabs {
                tabs: vec![page.clone()],
                name: "Work".into(),
                pinned: true,
            })),
            Kind::Shared => {}
        }
        let plain = tab(&second, "https://plain.example/");
        for (window, tab) in [(&first, &page), (&second, &plain)] {
            let window = window.clone();
            act(Action::FocusWindow { window });
            act(Action::ActivateTab { tab: tab.clone() });
        }
        let host: Arc<dyn UiHost> = app.clone();
        let target = OpenWindowTarget {
            window_id: second.clone(),
            ..OpenWindowTarget::default()
        };
        let handle = cx
            .update(|cx| ardia_ui::open_browser_window(host, target, cx))
            .expect("the window opens");
        let state = app.store().snapshot();
        let key = state.tabs[&page].pin_key().to_owned();
        let mut tabs = state.tabs.values();
        let copy = tabs.find(|t| t.pin_key() == key && t.window_id == second);
        let copy = copy.expect("window two has the tab").id.clone();
        let tasks = Rc::new(RefCell::new(Vec::new()));
        let it = Waiting {
            app,
            engine,
            handle,
            first,
            second,
            plain,
            page,
            copy,
            key,
            tasks,
        };
        it.settle(cx);
        let sink = it.tasks.clone();
        it.app
            .attach_spawner(move |task| sink.borrow_mut().push(task));
        it.click(&it.copy);
        assert!(it.waits(), "{kind:?}: the switch waits for the picture");
        it
    }

    fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..4 {
            self.app.pump();
            cx.run_until_parked();
        }
    }

    fn click(&self, tab: &TabId) {
        let tab = tab.clone();
        self.app.dispatch_action(Action::ActivateTab { tab }).ok();
    }

    fn waits(&self) -> bool {
        let state = self.app.store().snapshot();
        let bridge = self.app.bridge.lock();
        bridge
            .pin_handoffs
            .waiting_in(&self.second, &state)
            .is_some()
    }

    fn take_pictures(&self) {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let held = std::mem::take(&mut *self.tasks.borrow_mut());
        for mut task in held {
            if task.as_mut().poll(&mut context).is_pending() {
                self.tasks.borrow_mut().push(task);
            }
        }
    }

    fn run(&self, cx: &mut TestAppContext, way: Way, command: &str) {
        match way {
            Way::Key => {
                let action = RunCommand {
                    id: command.to_owned().into(),
                    shortcut_modifiers: None,
                };
                self.handle
                    .update(cx, |_, window, cx| {
                        window.dispatch_action(Box::new(action), cx)
                    })
                    .expect("the window is open");
            }
            Way::Menu => {
                let ran = self.app.run_menu_command(command, None);
                ran.expect("it ran");
            }
            Way::App => {
                let window = Some(self.second.clone());
                let ran = self.app.run_command_at(command, None, window, None);
                ran.expect("it ran");
            }
            Way::Cli => {
                let params = serde_json::json!({ "command": command });
                self.app.answer_control("run", &params).expect("it ran");
            }
        }
        self.settle(cx);
    }

    fn finish(self, cx: &mut TestAppContext) {
        self.handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("the window is open");
        self.app.begin_shutdown();
        cx.run_until_parked();
    }

    fn page_open(&self) -> bool {
        let state = self.app.store().snapshot();
        let mut tabs = state.tabs.values();
        tabs.any(|t| t.pin_key() == self.key && t.page.has_page())
    }

    fn shown_in(&self, window: &WindowId) -> (String, PageKind) {
        let state = self.app.store().snapshot();
        let shown = state.active_tab(window.as_str()).expect("a tab");
        (shown.pin_key().to_owned(), shown.page.kind.clone())
    }

    fn left_with(&self) -> Vec<String> {
        let state = self.app.store().snapshot();
        let windows = [&self.first, &self.second].into_iter();
        windows
            .map(|window| {
                let shown = state.active_tab(window.as_str()).expect("a tab");
                let tabs = state.window(window.as_str()).expect("a window");
                let kind = std::mem::discriminant(&shown.page.kind);
                format!("{} {kind:?} of {}", shown.url, tabs.tab_ids.len())
            })
            .collect()
    }

    fn assert_switched(&self, why: &str) {
        let page = (self.key.clone(), PageKind::Loaded);
        assert_eq!(self.shown_in(&self.second), page, "{why}");
        let (key, left) = self.shown_in(&self.first);
        assert_eq!(key, self.key, "{why}");
        assert!(matches!(left, PageKind::Frozen { .. }), "{why}: {left:?}");
    }

    fn assert_not_switched(&self, why: &str) {
        let page = (self.key.clone(), PageKind::Loaded);
        assert_eq!(self.shown_in(&self.first), page, "{why}");
    }
}

#[gpui::test]
fn close_tab_closes_the_tab_just_switched_to(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut wrong = Vec::new();
    for kind in KINDS {
        for way in WAYS {
            for pictured in [false, true] {
                if pictured && way != Way::Key {
                    continue;
                }
                let it = Waiting::open(cx, kind);
                if pictured {
                    it.take_pictures();
                    assert!(it.waits(), "{kind:?}: the window still draws the picture");
                }
                it.run(cx, way, "closeTab");
                it.take_pictures();
                it.settle(cx);
                let state = it.app.store().snapshot();
                if !state.tabs.contains_key(&it.plain) || it.page_open() {
                    wrong.push(format!("{kind:?}, {way:?}, picture taken: {pictured}"));
                }
                it.finish(cx);
            }
        }
    }
    assert!(wrong.is_empty(), "the wrong tab: {wrong:#?}");
}

#[gpui::test]
fn a_command_leaves_both_windows_as_after_a_switch_that_never_waited(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut wrong = Vec::new();
    for kind in KINDS {
        for command in AT_ONCE {
            let [quick, at_once] = [false, true].map(|at_once| {
                let it = Waiting::open(cx, kind);
                if at_once {
                    let tab = it.copy.clone();
                    let moved = it.app.store().dispatch(Action::ActivateTab { tab });
                    moved.expect("the page moves");
                    it.settle(cx);
                    assert!(!it.waits());
                }
                it.run(cx, Way::Key, command);
                for _ in 0..3 {
                    it.take_pictures();
                    it.settle(cx);
                }
                let left = it.left_with();
                it.finish(cx);
                left
            });
            if quick != at_once {
                wrong.push(format!("{kind:?}, {command}: {quick:?}, not {at_once:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[gpui::test]
fn a_page_closed_before_its_move_is_reported_does_not_come_back(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    for kind in [Kind::Row, Kind::TopApp] {
        let it = Waiting::open(cx, kind);
        let window = it.second.clone();
        let index = Some(0);
        let act = |action| it.app.dispatch_action(action).expect("done");
        act(Action::SelectTabAt { window, index });
        assert_eq!(it.shown_in(&it.second).0, it.key, "{kind:?}");
        act(Action::CloseTabs {
            tabs: vec![it.page.clone()],
            last_closes_window: false,
        });
        let before = it.app.store().snapshot().tabs.len();
        it.settle(cx);
        let state = it.app.store().snapshot();
        assert_eq!(state.tabs.len(), before, "{kind:?}: a tab was added");
        let shown = state.active_tab(it.second.as_str()).expect("a tab");
        assert_eq!(shown.id, it.plain, "{kind:?}");
        it.finish(cx);
    }
}

#[gpui::test]
fn a_page_with_unsaved_input_is_only_closed_if_the_person_leaves_it(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    for kind in KINDS {
        for (first, then) in [(true, None), (false, None), (false, Some(true))] {
            let why = format!("{kind:?}, leave: {first}, then: {then:?}");
            let it = Waiting::open(cx, kind);
            let page = it.app.engine_tab(&it.page).expect("the page is open");
            it.engine.set_asks_before_leaving(page, true).expect("open");
            let before = it.app.store().snapshot().tabs.len();
            it.run(cx, Way::Key, "closeTab");
            it.assert_switched(&why);
            assert_eq!(
                it.app.engine_tab(&it.page),
                Some(page),
                "{why}: still asked"
            );
            for (round, leave) in [Some(first), then].into_iter().flatten().enumerate() {
                if round > 0 {
                    it.run(cx, Way::Key, "closeTab");
                }
                it.take_pictures();
                assert!(it.engine.answer_leave_prompt(page, leave), "{why}: asked");
                for _ in 0..3 {
                    it.take_pictures();
                    it.settle(cx);
                }
                let state = it.app.store().snapshot();
                let closed = if leave && kind == Kind::Shared { 2 } else { 0 };
                assert_eq!(state.tabs.len(), before - closed, "{why}: the tabs");
                if leave {
                    assert!(!it.page_open(), "{why}: the page is closed");
                    let shown = state.active_tab(it.second.as_str()).expect("a tab");
                    assert_eq!(shown.id, it.plain, "{why}");
                } else {
                    it.assert_switched(&why);
                    assert_eq!(it.app.engine_tab(&it.page), Some(page), "{why}: same page");
                }
            }
            it.finish(cx);
        }
    }
}

#[gpui::test]
fn a_reload_reaches_the_tab_just_switched_to(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut wrong = Vec::new();
    for way in WAYS {
        for command in ["reload", "forceReload"] {
            let it = Waiting::open(cx, Kind::Row);
            let before = it.engine.calls().len();
            it.run(cx, way, command);
            let page = it.app.engine_tab(&it.page).expect("the page is open");
            let calls = it.engine.calls().split_off(before);
            let reloaded: Vec<_> = calls
                .iter()
                .filter_map(|call| match call {
                    MockCall::Tab(tab, TabCommand::Reload | TabCommand::ReloadIgnoringCache) => {
                        Some(*tab)
                    }
                    _ => None,
                })
                .collect();
            if reloaded != [page] {
                wrong.push(format!("{way:?}, {command}: {reloaded:?}, not {page:?}"));
            }
            it.finish(cx);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[gpui::test]
fn no_other_command_completes_a_waiting_switch(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut completes = Vec::new();
    let mut it = Waiting::open(cx, Kind::Row);
    for command in Command::ALL {
        let args = command.spec().variants.iter().map(|variant| variant.arg);
        for arg in std::iter::once(None).chain(args.map(Some)) {
            let id = arg.map_or(command.id().to_owned(), |arg| {
                format!("{}:{arg}", command.id())
            });
            if it.app.complete_switch_before(&id, Some(&it.second), None) {
                completes.push(id);
                it.finish(cx);
                it = Waiting::open(cx, Kind::Row);
            }
            assert!(it.waits(), "{command:?} ended the wait");
        }
    }
    assert_eq!(completes, AT_ONCE);
    it.finish(cx);
}

#[gpui::test]
fn a_command_that_opens_a_box_leaves_a_waiting_switch_alone(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    for way in [Way::Key, Way::Menu] {
        for command in ["tabSwitcher:forward", "searchTabs", "bookmarkPage"] {
            let it = Waiting::open(cx, Kind::Row);
            it.run(cx, way, command);
            it.assert_not_switched(&format!("{way:?}, {command}"));
            it.finish(cx);
        }
    }
}

#[gpui::test]
fn the_switch_happens_once_and_the_other_window_gets_its_picture(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    for kind in KINDS {
        for pictured in [false, true] {
            let why = format!("{kind:?}, picture taken: {pictured}");
            let it = Waiting::open(cx, kind);
            if pictured {
                it.take_pictures();
            }
            it.run(cx, Way::Key, "reload");
            it.assert_switched(&why);
            it.click(&it.plain);
            it.settle(cx);
            for _ in 0..3 {
                it.take_pictures();
                it.settle(cx);
            }
            let plain = it.app.store().snapshot().tabs[&it.plain].clone();
            assert_eq!(it.shown_in(&it.second).0, plain.pin_key(), "{why}");
            assert!(it.app.frozen_picture(&it.first).is_some(), "{why}");
            it.finish(cx);
        }
    }
}

#[gpui::test]
fn only_a_switch_that_still_waits_in_that_window_is_completed(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let it = Waiting::open(cx, Kind::Row);
    assert!(!it.app.complete_waiting_switch(&it.first));
    it.assert_not_switched("the other window's command");
    let window = Some(it.second.clone());
    let named = Some(it.plain.clone());
    let ran = it.app.run_command_at("reload", None, window, named);
    ran.expect("it ran");
    it.assert_not_switched("a command that names its tab");
    assert!(it.app.complete_waiting_switch(&it.second));
    it.assert_switched("the window's own command");
    let state = it.app.store().snapshot();
    assert!(!it.app.complete_waiting_switch(&it.second));
    assert!(Arc::ptr_eq(&state, &it.app.store().snapshot()));
    it.finish(cx);

    let it = Waiting::open(cx, Kind::Row);
    let window = it.second.clone();
    let tab = NewTab::default();
    it.app
        .dispatch_action(Action::NewTab { window, tab })
        .expect("a tab");
    it.app.pump();
    assert!(!it.app.complete_waiting_switch(&it.second));
    it.assert_not_switched("another tab was picked first");
}

#[gpui::test]
fn a_link_that_waits_for_its_page_is_left_alone(cx: &mut TestAppContext) {
    let _threads = crate::test_fixtures::AppThreads::may_wake_windows(cx);
    let _scope = crate::control_scope::ControlScope::isolated();
    let it = Waiting::open(cx, Kind::Row);
    it.take_pictures();
    let patch = SettingsPatch::new().set("switchToExistingTab", "sameWindow");
    let from_sync = false;
    let act = |action| it.app.dispatch_action(action).expect("done");
    act(Action::UpdateSettings { patch, from_sync });
    let state = it.app.store().snapshot();
    let profile = &state.tabs[&it.page].profile_id;
    let second = &it.second;
    let link = crate::links::existing_tab(
        &state,
        second,
        profile,
        PAGE,
        None,
        None,
        Default::default(),
    );
    assert!(it.app.activate_link_tab(link.expect("the pinned tab")));
    assert!(it.waits());
    assert!(!it.app.complete_waiting_switch(&it.second));
    it.assert_not_switched("the link finishes on its own");
}
