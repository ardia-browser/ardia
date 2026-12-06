use std::collections::HashSet;

use ardia_state::{Action, BrowserState};
use serde_json::{Map, Value, json};

use crate::coordinator::AppCoordinator;
use crate::telemetry_events::{ago, bucket};

pub const LAST_WINDOW_RESTORED_EVENT: &str = "last_window_restored";
pub const QUITS_WITH_LAST_WINDOW: bool = cfg!(not(target_os = "macos"));
pub const LAST_WINDOW_QUITS: &str = "last_window_quits";
pub const BROWSER_WINDOWS_NEVER_SHOWN: &str = "browser_windows_never_shown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastWindowSource {
    Dock,
    Launch,
}

impl LastWindowSource {
    pub fn as_str(self) -> &'static str {
        match self {
            LastWindowSource::Dock => "dock",
            LastWindowSource::Launch => "launch",
        }
    }
}

pub fn restore_properties(
    state: &BrowserState,
    now: i64,
    source: LastWindowSource,
) -> Option<Map<String, Value>> {
    if state.main_window_for(None).is_some() {
        return None;
    }
    let entry = state.closed.windows.last().filter(|c| c.last_window)?;
    let tabs = i64::try_from(entry.tabs.len()).unwrap_or(i64::MAX);
    Some(Map::from_iter([
        ("source".to_owned(), json!(source.as_str())),
        (
            "tabs".to_owned(),
            json!(bucket(
                tabs,
                &[(0, "0"), (1, "1"), (5, "2-5"), (20, "6-20"), (50, "21-50")],
                "50+"
            )),
        ),
        ("pinned_shown".to_owned(), json!(entry.active_pin.is_some())),
        ("closed_for".to_owned(), json!(ago(now - entry.closed_at))),
    ]))
}

pub fn opens_a_fresh_window(state: &BrowserState) -> bool {
    state.main_window_for(None).is_none()
        && !state.closed.windows.last().is_some_and(|c| c.last_window)
}

#[cfg(test)]
type BeforeTheQuitCommits = Option<Box<dyn FnOnce(&AppCoordinator)>>;

#[cfg(test)]
thread_local! {
    static BEFORE_THE_QUIT_COMMITS: std::cell::RefCell<BeforeTheQuitCommits> =
        const { std::cell::RefCell::new(None) };
}

#[derive(Default)]
pub struct LastWindowWatch {
    armed: bool,
    utility_windows: HashSet<u64>,
    links_deciding: usize,
}

fn opens_a_window(effect: &crate::ShellEffect) -> bool {
    matches!(
        effect,
        crate::ShellEffect::OpenBrowserWindow { .. }
            | crate::ShellEffect::OpenUtility(_)
            | crate::ShellEffect::OpenSettings(_)
            | crate::ShellEffect::OpenPluginSettings(_)
    )
}

pub fn has_no_browser_window(state: &BrowserState) -> bool {
    !state.windows.values().any(|window| window.kind.has_tabs())
}

impl AppCoordinator {
    fn has_a_window_left(&self) -> bool {
        if self.effects.lock().iter().any(opens_a_window) {
            return true;
        }
        {
            let bridge = self.bridge.lock();
            if !bridge.windows.is_empty() || !bridge.last_window.utility_windows.is_empty() {
                return true;
            }
        }
        !has_no_browser_window(&self.store().snapshot())
    }

    fn work_will_open_a_window(&self) -> bool {
        self.bridge.lock().last_window.links_deciding > 0 || !self.pending_urls.lock().is_empty()
    }

    fn a_download_running_or_paused_keeps_ardia_open(&self) -> bool {
        self.downloads_in_progress() > 0
    }

    fn a_quit_is_already_asked(&self) -> bool {
        self.quit_attempt.lock().is_some()
    }

    pub(crate) fn link_deciding(&self) {
        self.bridge.lock().last_window.links_deciding += 1;
    }

    pub(crate) fn link_decided(&self) {
        let none_left = {
            let mut bridge = self.bridge.lock();
            bridge.last_window.links_deciding = bridge.last_window.links_deciding.saturating_sub(1);
            bridge.last_window.links_deciding == 0
        };
        if none_left {
            self.wake();
        }
    }

    pub fn note_utility_window_opened(&self, window: gpui::WindowId) {
        self.bridge
            .lock()
            .last_window
            .utility_windows
            .insert(window.as_u64());
    }

    pub fn note_gpui_window_closed(&self, window: gpui::WindowId) {
        let was_utility = self
            .bridge
            .lock()
            .last_window
            .utility_windows
            .remove(&window.as_u64());
        if was_utility {
            self.wake();
        }
    }

    pub(crate) fn open_a_window_for_an_empty_relaunch(&self) {
        if !self.config.quits_with_last_window || !has_no_browser_window(&self.store().snapshot()) {
            return;
        }
        ardia_telemetry::counts::count(crate::launch_open::WINDOWLESS_HAND_OFFS);
        self.open_home_window_now(None);
    }

    pub(crate) fn browser_window_could_not_open(&self, window: &ardia_state::ids::WindowId) {
        ardia_telemetry::counts::count(BROWSER_WINDOWS_NEVER_SHOWN);
        if !self.config.quits_with_last_window {
            return;
        }
        let window = window.clone();
        self.post(move |app| {
            let still_listed = app.store().snapshot().window(window.as_str()).is_some();
            if still_listed && app.gpui_window(&window).is_none() {
                app.dispatch_quietly(Action::CloseWindow { window });
            }
        });
    }

    pub(crate) fn settle_last_window_quit(&self) {
        if !self.config.quits_with_last_window || self.is_shutting_down() {
            return;
        }
        if self.has_a_window_left() {
            self.bridge.lock().last_window.armed = true;
            return;
        }
        if !self.bridge.lock().last_window.armed
            || self.work_will_open_a_window()
            || self.a_download_running_or_paused_keeps_ardia_open()
            || self.a_quit_is_already_asked()
        {
            return;
        }
        #[cfg(test)]
        BEFORE_THE_QUIT_COMMITS.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook(self);
            }
        });
        {
            let queued = self.jobs.lock();
            if !queued.is_empty() || !self.pending_urls.lock().is_empty() || !self.feed.is_idle() {
                return;
            }
            self.request_quit();
        }
        if !self.is_shutting_down() {
            return;
        }
        self.bridge.lock().last_window.armed = false;
        ardia_telemetry::counts::count(LAST_WINDOW_QUITS);
        log::info!("the last window closed, so Ardia quits");
    }

    pub(crate) fn open_last_window_or_new(&self, source: LastWindowSource) {
        if opens_a_fresh_window(&self.store().snapshot()) {
            self.open_home_window_now(None);
            return;
        }
        let restoring = restore_properties(
            &self.store().snapshot(),
            ardia_state::store::now_ms(),
            source,
        );
        let consent = crate::counted::token();
        self.dispatch_quietly(Action::OpenLastWindowOrNew);
        if let Some(props) = restoring {
            ardia_telemetry::capture_for(LAST_WINDOW_RESTORED_EVENT, props, consent.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use ardia_engine::{BrowserEngine, MockBrowserEngine};
    use ardia_state::BrowserStore;
    use ardia_state::ids::IdGen;
    use ardia_state::persistence::session::{LoadOptions, SessionData};

    #[test]
    fn reopening_the_closed_last_window_reports_it_and_a_fresh_window_does_not() {
        let now = 1_795_000_000_000;
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(SessionData::fresh(LoadOptions::default()), now),
            IdGen::with_launch("w129"),
        ));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, crate::CoordinatorConfig::default());
        assert_eq!(
            restore_properties(&app.store().snapshot(), now, LastWindowSource::Launch),
            None
        );
        app.open_last_window_or_new(LastWindowSource::Launch);
        let window = app.store().snapshot().window_order[0].clone();
        let tab = app
            .store()
            .snapshot()
            .active_tab(window.as_str())
            .map(|tab| tab.id.clone())
            .expect("a tab");
        app.dispatch_quietly(Action::Navigate {
            tab,
            input: "https://kept.example/".into(),
        });
        assert_eq!(
            restore_properties(&app.store().snapshot(), now, LastWindowSource::Dock),
            None,
            "an open window is only focused"
        );
        app.dispatch_quietly(Action::CloseWindow { window });
        let state = app.store().snapshot();
        let closed_at = state.closed.windows.last().expect("closed").closed_at;
        let props = restore_properties(&state, closed_at + 2 * 60_000, LastWindowSource::Dock)
            .expect("the last window comes back");
        assert_eq!(props["source"], json!("dock"));
        assert_eq!(props["tabs"], json!("1"));
        assert_eq!(props["pinned_shown"], json!(false));
        assert_eq!(props["closed_for"], json!("<10m"));
        let mut keys: Vec<String> = props.keys().cloned().collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ardia_telemetry::schema::old_events()[LAST_WINDOW_RESTORED_EVENT].fields
        );
        app.open_last_window_or_new(LastWindowSource::Dock);
        assert_eq!(app.store().snapshot().window_order.len(), 1);
    }

    fn started_with(quits_with_last_window: bool) -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>) {
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(
                SessionData::fresh(LoadOptions::default()),
                1_795_000_000_000,
            ),
            IdGen::with_launch("w7140"),
        ));
        let mock = Arc::new(MockBrowserEngine::started());
        let engine: Arc<dyn BrowserEngine> = mock.clone();
        let app = AppCoordinator::new(
            store,
            engine,
            crate::CoordinatorConfig {
                quits_with_last_window,
                ..crate::CoordinatorConfig::default()
            },
        );
        app.start();
        settle(&app);
        app.take_effects();
        (app, mock)
    }

    fn started(quits_with_last_window: bool) -> Arc<AppCoordinator> {
        started_with(quits_with_last_window).0
    }

    fn settle(app: &AppCoordinator) {
        for _ in 0..12 {
            app.poll_parked();
            if app.pump().rounds == 0 && app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn browser_windows(app: &AppCoordinator) -> Vec<ardia_state::ids::WindowId> {
        let state = app.store().snapshot();
        state
            .window_order
            .iter()
            .filter(|window| state.windows[*window].kind.has_tabs())
            .cloned()
            .collect()
    }

    fn quit(app: &AppCoordinator) -> bool {
        app.take_effects().contains(&crate::ShellEffect::Quit)
    }

    fn close(app: &AppCoordinator, window: ardia_state::ids::WindowId) -> bool {
        app.dispatch_action(Action::CloseWindow { window }).unwrap();
        settle(app);
        quit(app)
    }

    fn download(app: &AppCoordinator, engine: &MockBrowserEngine, state: &str) {
        let profile = app.service_profile_dir(&ardia_state::ids::ProfileId::default_profile());
        engine.emit(ardia_engine::EngineEvent::Download(
            ardia_engine::DownloadEvent::Changed {
                profile,
                item: Box::new(ardia_engine::DownloadItem {
                    id: "slow".into(),
                    url: "https://files.example/big.iso".into(),
                    filename: "big.iso".into(),
                    state: state.into(),
                    received: 10.0,
                    total: 1_000.0,
                    ..ardia_engine::DownloadItem::default()
                }),
            },
        ));
        settle(app);
    }

    #[test]
    fn closing_the_last_window_quits_on_linux_and_windows_but_not_on_macos() {
        assert_eq!(QUITS_WITH_LAST_WINDOW, !cfg!(target_os = "macos"));
        let app = started(true);
        let first = browser_windows(&app)[0].clone();
        app.dispatch_action(Action::OpenWindow {
            kind: ardia_state::windows::WindowKind::Main,
            profile: None,
            url: Some("https://second.example/".into()),
            frame: None,
        })
        .unwrap();
        settle(&app);
        app.take_effects();
        assert_eq!(browser_windows(&app).len(), 2);
        assert!(!close(&app, first), "another window is still open");
        assert!(!app.is_shutting_down());
        let last = browser_windows(&app)[0].clone();
        assert!(close(&app, last), "the last window closing quits");
        assert!(app.is_shutting_down());

        let app = started(false);
        let last = browser_windows(&app)[0].clone();
        assert!(!close(&app, last), "macOS keeps running without windows");
        assert!(!app.is_shutting_down());
        assert!(browser_windows(&app).is_empty());
    }

    #[test]
    fn closing_the_only_tab_of_the_last_window_quits() {
        let app = started(true);
        let window = browser_windows(&app)[0].clone();
        let tab = app.store().snapshot().windows[&window].tab_ids[0].clone();
        app.dispatch_action(Action::CloseTabs {
            tabs: vec![tab],
            last_closes_window: true,
        })
        .unwrap();
        settle(&app);
        assert!(browser_windows(&app).is_empty());
        assert!(quit(&app), "the window went with its last tab");
        assert!(app.is_shutting_down());
    }

    #[test]
    fn a_launch_handed_off_in_the_turn_the_last_window_closes_keeps_ardia_open() {
        for params in [
            serde_json::json!({ "private": false, "urls": [] }),
            serde_json::json!({ "private": false, "urls": ["https://a.test/"] }),
        ] {
            let _scope = crate::control_scope::ControlScope::isolated();
            let (app, engine) = started_with(true);
            let window = browser_windows(&app)[0].clone();
            let engine_window = app.engine_window(&window).expect("bound");
            engine.emit(ardia_engine::EngineEvent::WindowClosed {
                window: engine_window,
            });
            let answer = Arc::new(parking_lot::Mutex::new(None));
            let answered = answer.clone();
            let asked = params.clone();
            app.post(move |app| {
                *answered.lock() = Some(app.answer_control("open_window", &asked));
            });
            settle(&app);
            let answer = answer.lock().take().expect("answered");
            assert!(answer.is_ok(), "{params}: {answer:?}");
            assert!(!quit(&app), "{params}");
            assert!(!app.is_shutting_down(), "{params}");
            assert_eq!(browser_windows(&app).len(), 1, "{params}");
        }
    }

    #[test]
    fn a_last_window_closed_during_a_download_waits_for_it_instead_of_asking() {
        let (app, engine) = started_with(true);
        download(&app, &engine, "downloading");
        assert_eq!(app.downloads_in_progress(), 1);
        app.take_effects();
        let last = browser_windows(&app)[0].clone();
        app.dispatch_action(Action::CloseWindow { window: last })
            .unwrap();
        settle(&app);
        let effects = app.take_effects();
        assert!(
            !effects.iter().any(|effect| matches!(
                effect,
                crate::ShellEffect::Quit | crate::ShellEffect::ConfirmQuitWithDownloads { .. }
            )),
            "{effects:?}"
        );
        assert!(!app.is_shutting_down());
        download(&app, &engine, "finished");
        assert_eq!(app.downloads_in_progress(), 0);
        assert!(quit(&app), "the quit goes ahead once the download is done");
        assert!(app.is_shutting_down());
    }

    #[test]
    fn a_link_handed_off_while_a_hook_decides_it_keeps_ardia_open_until_it_opens() {
        hand_a_link_to_a_hook(7_140_001, serde_json::Value::Null);
    }

    #[test]
    fn a_link_its_hook_cancels_after_the_last_close_wakes_the_quit_check() {
        hand_a_link_to_a_hook(7_140_002, serde_json::json!({"cancel": true}));
    }

    fn hand_a_link_to_a_hook(connection: u64, hook_answer: serde_json::Value) {
        let _scope = crate::control_scope::ControlScope::isolated();
        let hooks = serde_json::json!({"hooks": [
            {"name": "Ask", "on": "tab.opening", "match": ["*://ask.test/*"], "run": ["/bin/cat"]}
        ]});
        let dir = tempfile::tempdir().expect("dir");
        std::fs::create_dir_all(dir.path().join("config")).expect("config");
        std::fs::write(dir.path().join("config/hooks.json"), hooks.to_string()).expect("hooks");
        let mut approvals = ardia_state::automation_rules::Approvals::default();
        for hook in ardia_state::automation_rules::parse_hooks_document(&hooks).hooks {
            if let Some(rule) = ardia_state::automation_rules::approval_for(&hook) {
                approvals.approve(rule, 1.0);
            }
        }
        std::fs::write(
            dir.path()
                .join(ardia_state::automation_rules::APPROVALS_DOC),
            approvals.to_value().to_string(),
        )
        .expect("approvals");
        let store = Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(
                SessionData::fresh(LoadOptions::default()),
                1_795_000_000_000,
            ),
            IdGen::with_launch(format!("w7140h{connection}")),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        let shared: Arc<dyn BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(
            store,
            shared,
            crate::CoordinatorConfig {
                data_dir: Some(dir.path().to_path_buf()),
                scratch: true,
                quits_with_last_window: true,
                ..crate::CoordinatorConfig::default()
            },
        );
        let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let woken = wakes.clone();
        app.set_waker(move || {
            woken.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        app.start();
        settle(&app);
        let written = Arc::new(parking_lot::Mutex::new(Vec::<u8>::new()));
        struct Lines(Arc<parking_lot::Mutex<Vec<u8>>>);
        impl std::io::Write for Lines {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        crate::control_events::connected(
            connection,
            Arc::new(parking_lot::Mutex::new(Box::new(Lines(written.clone())))),
        );
        app.control_subscribe(
            connection,
            &serde_json::json!({"events": [], "hooks": hooks["hooks"]}),
        )
        .expect("subscribed");
        app.take_effects();
        let window = browser_windows(&app)[0].clone();
        let engine_window = app.engine_window(&window).expect("bound");
        engine.emit(ardia_engine::EngineEvent::WindowClosed {
            window: engine_window,
        });
        app.post(|app| {
            app.answer_control(
                "open_url",
                &serde_json::json!({ "url": "https://ask.test/x" }),
            )
            .expect("taken");
        });
        let asked = || {
            String::from_utf8_lossy(&written.lock())
                .lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .find_map(|line| line.get("decide").cloned())
        };
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let decide = loop {
            settle(&app);
            if let Some(decide) = asked() {
                break decide;
            }
            assert!(std::time::Instant::now() < until, "the hook is asked");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(
            !quit(&app) && !app.is_shutting_down(),
            "the link is still waiting for the hook"
        );
        let wakes_before = wakes.load(std::sync::atomic::Ordering::SeqCst);
        crate::control_decide::answer(
            connection,
            &serde_json::json!({"decide": decide, "answer": hook_answer}),
        )
        .expect("answered");
        if hook_answer.is_null() {
            for _ in 0..50 {
                settle(&app);
                if !browser_windows(&app).is_empty() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let state = app.store().snapshot();
            assert!(
                state
                    .tabs
                    .values()
                    .any(|tab| tab.url == "https://ask.test/x"),
                "the link opened"
            );
            assert!(!quit(&app) && !app.is_shutting_down());
        } else {
            for _ in 0..50 {
                app.poll_parked();
                if app.bridge.lock().last_window.links_deciding == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(app.bridge.lock().last_window.links_deciding, 0);
            assert!(
                wakes.load(std::sync::atomic::Ordering::SeqCst) > wakes_before,
                "the cancelled link wakes the pump to check for the quit"
            );
            settle(&app);
            assert!(quit(&app), "nothing is left, so Ardia quits");
        }
        crate::control_events::closed(connection);
    }

    #[test]
    fn an_open_utility_window_keeps_ardia_open_and_closing_it_last_quits() {
        let app = started(true);
        let settings = gpui::WindowId::from(714_001u64);
        app.note_utility_window_opened(settings);
        let last = browser_windows(&app)[0].clone();
        assert!(!close(&app, last), "Settings is still on screen");
        assert!(!app.is_shutting_down());
        app.note_gpui_window_closed(gpui::WindowId::from(714_002u64));
        settle(&app);
        assert!(!quit(&app), "another window closing changes nothing");
        app.note_gpui_window_closed(settings);
        settle(&app);
        assert!(quit(&app), "the last window on screen closed");
        assert!(app.is_shutting_down());
    }

    #[test]
    fn a_pending_quit_question_holds_the_last_window_quit_until_it_ends() {
        for answer in [
            crate::close_warnings::WarningAnswer::default(),
            crate::close_warnings::WarningAnswer {
                dismissed: true,
                ..Default::default()
            },
        ] {
            let capture = crate::close_warnings::WarningCaptureGuard::new();
            let app = started(true);
            app.dispatch_action(Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("warnBeforeQuitting", true),
                from_sync: false,
            })
            .unwrap();
            settle(&app);
            app.request_quit_from_user();
            settle(&app);
            let reply = capture.take_reply().expect("the quit question is up");
            app.take_effects();
            let last = browser_windows(&app)[0].clone();
            assert!(!close(&app, last), "{answer:?}: the question is still up");
            assert!(!app.is_shutting_down());
            let _ = reply.send(answer);
            settle(&app);
            assert!(
                quit(&app),
                "{answer:?}: the quit goes ahead once the question ends"
            );
            assert!(app.is_shutting_down(), "{answer:?}");
        }
    }

    #[test]
    fn an_empty_relaunch_opens_a_window_only_where_ardia_quits_with_its_last_window() {
        let _scope = crate::control_scope::ControlScope::isolated();
        for quits_with_last_window in [true, false] {
            let (app, engine) = started_with(quits_with_last_window);
            download(&app, &engine, "downloading");
            let last = browser_windows(&app)[0].clone();
            app.dispatch_action(Action::CloseWindow { window: last })
                .unwrap();
            settle(&app);
            assert!(browser_windows(&app).is_empty());
            assert!(!app.is_shutting_down());
            engine.emit(ardia_engine::EngineEvent::OpenUrls {
                urls: Vec::new(),
                sender: None,
            });
            settle(&app);
            assert_eq!(
                browser_windows(&app).len(),
                usize::from(quits_with_last_window),
                "quits_with_last_window={quits_with_last_window}"
            );
        }
    }

    #[test]
    fn a_settings_link_handed_off_in_the_last_close_turn_opens_settings_and_stays() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let (app, engine) = started_with(true);
        let window = browser_windows(&app)[0].clone();
        let engine_window = app.engine_window(&window).expect("bound");
        engine.emit(ardia_engine::EngineEvent::WindowClosed {
            window: engine_window,
        });
        app.post(|app| {
            app.answer_control(
                "open_url",
                &serde_json::json!({ "url": "ardia://settings" }),
            )
            .expect("taken");
        });
        settle(&app);
        let effects = app.take_effects();
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, crate::ShellEffect::OpenSettings(_))),
            "{effects:?}"
        );
        assert!(
            !effects.contains(&crate::ShellEffect::Quit) && !app.is_shutting_down(),
            "{effects:?}"
        );
        let settings = gpui::WindowId::from(714_003u64);
        app.note_utility_window_opened(settings);
        settle(&app);
        assert!(!quit(&app) && !app.is_shutting_down());
        app.note_gpui_window_closed(settings);
        settle(&app);
        assert!(quit(&app), "closing Settings, the last window, quits");
    }

    #[test]
    fn a_launch_queued_just_before_the_quit_commits_is_served_first() {
        let (app, engine) = started_with(true);
        download(&app, &engine, "downloading");
        let last = browser_windows(&app)[0].clone();
        app.dispatch_action(Action::CloseWindow { window: last })
            .unwrap();
        settle(&app);
        assert!(browser_windows(&app).is_empty() && !app.is_shutting_down());
        let profile = app.service_profile_dir(&ardia_state::ids::ProfileId::default_profile());
        app.engine_download_changed(
            profile,
            ardia_engine::DownloadItem {
                id: "slow".into(),
                url: "https://files.example/big.iso".into(),
                filename: "big.iso".into(),
                state: "finished".into(),
                received: 1_000.0,
                total: 1_000.0,
                ..ardia_engine::DownloadItem::default()
            },
        );
        assert_eq!(app.downloads_in_progress(), 0);
        app.post(|app| {
            app.answer_control("open_window", &serde_json::json!({}))
                .expect("a window opens");
        });
        app.settle_last_window_quit();
        assert!(
            !app.is_shutting_down(),
            "a launch queued before the commit is served first"
        );
        settle(&app);
        assert_eq!(browser_windows(&app).len(), 1);
        assert!(!quit(&app) && !app.is_shutting_down());
    }

    #[test]
    fn a_browser_window_that_never_opened_doesnt_keep_ardia_running() {
        let app = started(true);
        let settings = gpui::WindowId::from(714_004u64);
        app.note_utility_window_opened(settings);
        let last = browser_windows(&app)[0].clone();
        assert!(!close(&app, last));
        app.answer_control("open_window", &serde_json::json!({}))
            .unwrap();
        settle(&app);
        let failed = browser_windows(&app)[0].clone();
        app.take_effects();
        app.browser_window_could_not_open(&failed);
        settle(&app);
        assert!(browser_windows(&app).is_empty(), "its row is gone");
        assert!(!quit(&app), "Settings is still on screen");
        app.note_gpui_window_closed(settings);
        settle(&app);
        assert!(quit(&app), "no window is left on screen");
    }

    fn windowless_with_a_download_that_just_finished(
        app: &AppCoordinator,
        engine: &MockBrowserEngine,
    ) {
        download(app, engine, "downloading");
        let last = browser_windows(app)[0].clone();
        app.dispatch_action(Action::CloseWindow { window: last })
            .unwrap();
        settle(app);
        assert!(browser_windows(app).is_empty() && !app.is_shutting_down());
        let profile = app.service_profile_dir(&ardia_state::ids::ProfileId::default_profile());
        app.engine_download_changed(
            profile,
            ardia_engine::DownloadItem {
                id: "slow".into(),
                url: "https://files.example/big.iso".into(),
                filename: "big.iso".into(),
                state: "finished".into(),
                received: 1_000.0,
                total: 1_000.0,
                ..ardia_engine::DownloadItem::default()
            },
        );
        assert_eq!(app.downloads_in_progress(), 0);
    }

    #[test]
    fn a_queued_launch_link_that_lands_just_before_the_quit_commits_is_opened() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let (app, engine) = started_with(true);
        windowless_with_a_download_that_just_finished(&app, &engine);
        BEFORE_THE_QUIT_COMMITS.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(|app: &AppCoordinator| {
                app.queue_urls(["https://queued.test/".to_owned()]);
            }));
        });
        app.settle_last_window_quit();
        assert!(!app.is_shutting_down(), "the queued link holds the quit");
        settle(&app);
        let state = app.store().snapshot();
        assert!(
            state
                .tabs
                .values()
                .any(|tab| tab.url == "https://queued.test/"),
            "the queued link opened"
        );
        assert!(!quit(&app) && !app.is_shutting_down());
    }

    #[test]
    fn a_browser_window_that_never_opened_goes_without_the_close_warning_and_can_be_reopened() {
        let app = started(true);
        let visible = browser_windows(&app)[0].clone();
        let opened = app
            .dispatch_action(Action::OpenWindow {
                kind: ardia_state::windows::WindowKind::Main,
                profile: None,
                url: Some("https://one.test/".into()),
                frame: None,
            })
            .unwrap();
        let failed = opened.window.expect("a window");
        app.dispatch_action(Action::NewTab {
            window: failed.clone(),
            tab: ardia_state::actions::NewTab {
                url: Some("https://two.test/".into()),
                background: true,
                ..ardia_state::actions::NewTab::default()
            },
        })
        .unwrap();
        settle(&app);
        assert!(app.store().snapshot().settings.warn_before_closing_window);
        app.take_effects();
        app.browser_window_could_not_open(&failed);
        settle(&app);
        assert_eq!(
            browser_windows(&app),
            std::slice::from_ref(&visible),
            "its row is gone"
        );
        assert!(
            app.store()
                .snapshot()
                .closed
                .windows
                .iter()
                .any(|closed| closed
                    .tabs
                    .iter()
                    .any(|tab| tab.snapshot.url == "https://two.test/")),
            "its tabs can be reopened"
        );
        assert!(
            close(&app, visible),
            "closing the last window on screen quits"
        );
    }
}
