use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;

use ardia_engine::{BrowserEngine, EngineProfileId, EngineTabId, EngineWindowId, LazyTab};
use ardia_state::model::PageKind;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, ProfileId, TabId};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;

pub(crate) const BACKGROUND_OPENED: &str = "background_tabs_opened_for_extensions";
pub(crate) const PROFILES_DOC: &str = "profiles-with-extensions.json";
const PROFILES_VERSION: u64 = 1;
const MAX_PROFILES_DOC_BYTES: u64 = 64 * 1024;
pub(crate) const BACKGROUND_OPENS_PER_PASS: usize = 24;

#[derive(Debug, Default)]
pub(crate) struct ExtensionProfiles {
    read: bool,
    with_extensions: BTreeSet<String>,
    asked: HashSet<ProfileId>,
}

pub(crate) fn has_user_extension(reply: &Value, data_dir: Option<&Path>) -> bool {
    reply
        .get("extensions")
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter().any(|row| {
                row.get("enabled").and_then(Value::as_bool) == Some(true)
                    && !data_dir
                        .is_some_and(|dir| crate::user_scripts::is_scripts_extension(row, dir))
            })
        })
}

pub(crate) fn read_profiles(dir: &Path) -> BTreeSet<String> {
    crate::opened_file::read_regular(
        &dir.join(PROFILES_DOC),
        MAX_PROFILES_DOC_BYTES,
        crate::opened_file::Links::Refuse,
    )
    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    .filter(|doc| doc.get("version").and_then(Value::as_u64) == Some(PROFILES_VERSION))
    .and_then(|doc| doc.get("profiles").and_then(Value::as_array).cloned())
    .map(|rows| {
        rows.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

pub(crate) fn write_profiles(dir: &Path, profiles: &BTreeSet<String>) -> std::io::Result<()> {
    let doc = json!({ "version": PROFILES_VERSION, "profiles": profiles });
    let staging = dir.join(format!(".{PROFILES_DOC}.{}.tmp", uuid::Uuid::new_v4()));
    std::fs::write(&staging, doc.to_string())?;
    std::fs::rename(&staging, dir.join(PROFILES_DOC)).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })
}

fn waits_unopened(tab: &Tab, shown: &HashSet<TabId>) -> bool {
    tab.page.kind == PageKind::Idle
        && tab.live.navigation.is_none()
        && !tab.live.peek
        && !tab.live.hidden_by_extension
        && !shown.contains(&tab.id)
}

impl AppCoordinator {
    pub(crate) fn open_background_tabs_for_extensions(
        &self,
        state: &BrowserState,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        if !engine.supports_lazy_tabs() {
            return;
        }
        let shown = crate::tab_lifecycle::shown_everywhere(state);
        let mut opened = 0;
        for window in state
            .window_order
            .iter()
            .filter_map(|id| state.window(id.as_str()))
            .filter(|window| window.kind == WindowKind::Main)
        {
            for tab in &window.tab_ids {
                let Some(listed) = state
                    .tab(tab.as_str())
                    .filter(|t| t.window_id == window.id && waits_unopened(t, &shown))
                else {
                    continue;
                };
                let blank = crate::tab_lifecycle::is_blank_new_tab(listed)
                    && !listed.is_incognito()
                    && listed.container_id.is_none();
                if !(blank || crate::extension_hides::restorable(listed))
                    || self.engine_tab(tab).is_some()
                {
                    continue;
                }
                {
                    let bridge = self.bridge.lock();
                    if bridge.background_tried.contains(tab)
                        || bridge.pending_restores.contains_key(tab)
                        || bridge.closing_rows.contains(tab)
                    {
                        continue;
                    }
                }
                if !self.profile_has_extensions(&listed.profile_id) {
                    continue;
                }
                if opened == BACKGROUND_OPENS_PER_PASS {
                    self.mark_dirty();
                    return;
                }
                let tried = if blank {
                    self.open_blank_for_extensions(listed, engine)
                } else {
                    self.open_in_background(listed, engine)
                };
                if tried {
                    opened += 1;
                }
            }
        }
    }

    fn open_in_background(&self, listed: &Tab, engine: &Arc<dyn BrowserEngine>) -> bool {
        let tab = &listed.id;
        let Some(engine_window) = self.engine_window(&listed.window_id) else {
            return false;
        };
        let Some(profile) = self.resolve_profile(&listed.profile_id) else {
            return false;
        };
        if self.engine_profile(&listed.profile_id) != Some(profile) {
            return false;
        }
        {
            let mut bridge = self.bridge.lock();
            bridge.background_tried.insert(tab.clone());
            bridge.background_opens.insert(tab.clone());
        }
        if let Some(key) = listed.page.pending_restore() {
            self.restore_through_engine(tab, key, &listed.profile_id, engine);
            return true;
        }
        if self.restore_saved_history(listed, engine) {
            return true;
        }
        self.bridge.lock().background_opens.remove(tab);
        self.open_unloaded_for_extensions(tab, listed, engine, engine_window, profile, None);
        true
    }

    fn open_blank_for_extensions(&self, listed: &Tab, engine: &Arc<dyn BrowserEngine>) -> bool {
        let tab = &listed.id;
        let Some(engine_window) = self.engine_window(&listed.window_id) else {
            return false;
        };
        let Some(profile) = self.resolve_profile(&listed.profile_id) else {
            return false;
        };
        if self.engine_profile(&listed.profile_id) != Some(profile) {
            return false;
        }
        self.bridge.lock().background_tried.insert(tab.clone());
        let opened = engine.open_lazy_tab(
            engine_window,
            LazyTab {
                url: ardia_state::tabs::BLANK_ADDRESS.to_owned(),
                title: None,
                state: None,
                profile,
            },
        );
        match opened {
            Ok(engine_tab) => {
                self.bind_tab_in(tab, engine_tab, &listed.window_id, Some(profile));
                ardia_telemetry::counts::count(BACKGROUND_OPENED);
                self.mark_dirty();
            }
            Err(problem) => log::info!("a restored New Tab couldn't be opened unloaded: {problem}"),
        }
        true
    }

    pub(crate) fn shows_new_tabs_to_extensions(&self, profile: &ProfileId) -> bool {
        self.engine()
            .is_some_and(|engine| engine.supports_lazy_tabs())
            && self.profile_has_extensions(profile)
    }

    pub(crate) fn open_unloaded_for_extensions(
        &self,
        tab: &TabId,
        listed: &Tab,
        engine: &Arc<dyn BrowserEngine>,
        engine_window: EngineWindowId,
        profile: EngineProfileId,
        state: Option<&str>,
    ) -> Option<EngineTabId> {
        let opened = self.open_unloaded(tab, listed, engine, engine_window, profile, state);
        if opened.is_some() {
            ardia_telemetry::counts::count(BACKGROUND_OPENED);
        }
        opened
    }

    pub(crate) fn takes_background_open(&self, state: &BrowserState, tab: &TabId) -> bool {
        self.bridge.lock().background_opens.remove(tab)
            && !crate::tab_lifecycle::shown_everywhere(state).contains(tab)
    }

    fn read_extension_profiles(&self) {
        if self.bridge.lock().extension_profiles.read {
            return;
        }
        let saved = self
            .config
            .data_dir
            .as_deref()
            .map(read_profiles)
            .unwrap_or_default();
        let mut bridge = self.bridge.lock();
        if !bridge.extension_profiles.read {
            bridge.extension_profiles.read = true;
            bridge.extension_profiles.with_extensions = saved;
        }
    }

    fn profile_has_extensions(&self, profile: &ProfileId) -> bool {
        self.read_extension_profiles();
        let (known, ask) = {
            let mut bridge = self.bridge.lock();
            let profiles = &mut bridge.extension_profiles;
            (
                profiles.with_extensions.contains(profile.as_str()),
                profiles.asked.insert(profile.clone()),
            )
        };
        if ask {
            self.fetch_extensions(profile);
        }
        known
    }

    pub(crate) fn note_extension_list(&self, profile: &ProfileId, reply: &Value) {
        if profile.is_incognito() {
            return;
        }
        self.read_extension_profiles();
        let has = has_user_extension(reply, self.config.data_dir.as_deref());
        let changed = {
            let mut bridge = self.bridge.lock();
            let profiles = &mut bridge.extension_profiles;
            profiles.asked.insert(profile.clone());
            let changed = if has {
                profiles.with_extensions.insert(profile.as_str().to_owned())
            } else {
                profiles.with_extensions.remove(profile.as_str())
            };
            changed.then(|| profiles.with_extensions.clone())
        };
        let Some(saved) = changed else {
            return;
        };
        if let Some(dir) = self.config.data_dir.as_deref()
            && let Err(problem) = write_profiles(dir, &saved)
        {
            log::info!("the profiles with extensions weren't saved: {problem}");
        }
        if has {
            self.mark_dirty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::mock::MockCall;
    use ardia_engine::{EngineBackend, LazyTab, MockBrowserEngine, TabCommand};
    use ardia_state::actions::{Action, NewTab};
    use ardia_state::ids::IdGen;
    use ardia_state::model::TabPage;
    use ardia_state::persistence::session::{LoadOptions, SessionData, session_from_doc};
    use ardia_state::{BrowserStore, WindowId};

    const T0: i64 = 1_795_000_000_000;
    const PLAIN_URL: &str = "https://plain.example/";
    const HISTORY_URL: &str = "https://history.example/";
    const FRONT_URL: &str = "https://front.example/";

    fn extension_row(enabled: bool, path: &str) -> Value {
        json!({ "id": "stg", "name": "Groups", "enabled": enabled, "path": path })
    }

    fn listing(rows: Vec<Value>) -> Value {
        json!({ "extensions": rows })
    }

    fn pump_settled(app: &AppCoordinator) {
        for _ in 0..12 {
            if app.pump().rounds == 0 {
                break;
            }
        }
    }

    fn act(state: &mut BrowserState, ids: &IdGen, action: Action) -> ardia_state::actions::Outcome {
        state.apply(action, T0, ids).unwrap()
    }

    fn open_tab(state: &mut BrowserState, ids: &IdGen, window: &WindowId, url: &str) -> TabId {
        act(
            state,
            ids,
            Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some(url.to_owned()).filter(|url| !url.is_empty()),
                    ..NewTab::default()
                },
            },
        )
        .tab
        .unwrap()
    }

    struct Saved {
        state: BrowserState,
        plain: TabId,
        history: TabId,
        internal: TabId,
        asleep: TabId,
        blank: TabId,
        front: TabId,
        extra: Vec<TabId>,
    }

    fn saved_session(extra: usize) -> Saved {
        saved_session_in_front(extra, FRONT_URL)
    }

    fn saved_session_in_front(extra: usize, front_url: &str) -> Saved {
        let ids = IdGen::with_launch("saved");
        let mut state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), T0);
        let window = act(
            &mut state,
            &ids,
            Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            },
        )
        .window
        .unwrap();
        let plain = open_tab(&mut state, &ids, &window, PLAIN_URL);
        let history = open_tab(&mut state, &ids, &window, HISTORY_URL);
        let internal = open_tab(&mut state, &ids, &window, "ardia://bookmarks/");
        let asleep = open_tab(&mut state, &ids, &window, "https://asleep.example/");
        let blank = open_tab(&mut state, &ids, &window, "");
        let extra = (0..extra)
            .map(|n| {
                open_tab(
                    &mut state,
                    &ids,
                    &window,
                    &format!("https://extra{n}.example/"),
                )
            })
            .collect();
        let front = open_tab(&mut state, &ids, &window, front_url);
        let Value::Object(doc) = state.to_session_value() else {
            panic!("a session is an object");
        };
        let (data, _) = session_from_doc(doc, LoadOptions::default());
        let mut state = BrowserState::from_session(data, T0);
        if let Some(listed) = Arc::make_mut(&mut state.tabs).get_mut(&asleep) {
            Arc::make_mut(listed).page = TabPage::ASLEEP;
        }
        Saved {
            state,
            plain,
            history,
            internal,
            asleep,
            blank,
            front,
            extra,
        }
    }

    struct Launch {
        app: Arc<AppCoordinator>,
        engine: Arc<MockBrowserEngine>,
        saved: Saved,
        _profiles: tempfile::TempDir,
    }

    fn launch(
        saved: Saved,
        data_dir: Option<&Path>,
        before_start: impl FnOnce(&MockBrowserEngine),
    ) -> Launch {
        launch_with(saved, data_dir, false, before_start)
    }

    fn launch_with(
        saved: Saved,
        data_dir: Option<&Path>,
        delays_new_tab_pages: bool,
        before_start: impl FnOnce(&MockBrowserEngine),
    ) -> Launch {
        let profiles = tempfile::tempdir().unwrap();
        let file =
            crate::saved_history::history_file(&profiles.path().join("Default"), &saved.history);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let history = json!({
            "version": 1,
            "state": "SAVED-STATE",
            "url": HISTORY_URL,
            "generation": "g1",
        });
        std::fs::write(&file, history.to_string()).unwrap();
        let store = Arc::new(BrowserStore::in_memory(
            saved.state.clone(),
            IdGen::with_launch("tabs-for-extensions"),
        ));
        let engine = Arc::new(MockBrowserEngine::started().reporting(EngineBackend::Linux));
        engine.set_profile_root(profiles.path().to_string_lossy());
        engine.set_service_handler("ac_tab_history_generation", |_, _| {
            Ok(json!({ "generation": "g1" }))
        });
        engine.offer_lazy_tabs(true);
        before_start(&engine);
        let app = AppCoordinator::new(
            store,
            engine.clone(),
            crate::coordinator::CoordinatorConfig {
                scratch: true,
                delays_new_tab_pages,
                data_dir: data_dir.map(Path::to_path_buf),
                ..Default::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        let launched = Launch {
            app,
            engine,
            saved,
            _profiles: profiles,
        };
        launched.settle();
        launched
    }

    fn blank_rows(saved: &Saved) -> usize {
        saved
            .state
            .tabs
            .values()
            .filter(|tab| tab.url.is_empty() && tab.id != saved.front)
            .count()
    }

    fn opened_by_extensions() -> BTreeSet<String> {
        BTreeSet::from([
            PLAIN_URL.to_owned(),
            HISTORY_URL.to_owned(),
            ardia_state::tabs::BLANK_ADDRESS.to_owned(),
        ])
    }

    fn with_extension(engine: &MockBrowserEngine) {
        engine.set_service_handler("ac_extensions_list", |_, _| {
            Ok(listing(vec![extension_row(true, "/opt/groups")]))
        });
    }

    impl Launch {
        fn settle(&self) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut quiet = 0;
            while quiet < 4 && std::time::Instant::now() < deadline {
                pump_settled(&self.app);
                let parked = self.app.poll_parked();
                pump_settled(&self.app);
                quiet = if parked == 0 { quiet + 1 } else { 0 };
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        fn lazy_opens(&self) -> Vec<LazyTab> {
            self.engine
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    MockCall::OpenLazyTab(_, request) => Some(request),
                    _ => None,
                })
                .collect()
        }

        fn lazy_urls(&self) -> BTreeSet<String> {
            self.lazy_opens().into_iter().map(|open| open.url).collect()
        }

        fn history_reads(&self) -> usize {
            self.engine
                .calls()
                .iter()
                .filter(|call| {
                    matches!(call, MockCall::Service { name, .. } if name == "ac_tab_history_generation")
                })
                .count()
        }

        fn list_calls(&self) -> usize {
            self.engine
                .calls()
                .iter()
                .filter(|call| matches!(call, MockCall::Service { name, .. } if name == "ac_extensions_list"))
                .count()
        }
    }

    fn counted(name: &str) -> impl Fn() -> u64 {
        let consent = ardia_telemetry::consent_now();
        let _ = ardia_telemetry::counts::take(consent.as_ref());
        let name = name.to_owned();
        let seen = std::cell::Cell::new(0u64);
        move || {
            for (field, value) in ardia_telemetry::counts::take(consent.as_ref()) {
                if field == name {
                    seen.set(seen.get() + value.as_u64().unwrap_or(0));
                }
            }
            seen.get()
        }
    }

    #[test]
    fn with_an_extension_restored_background_tabs_open_unloaded_with_their_history() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let opened = counted(BACKGROUND_OPENED);
        let l = launch(saved_session(0), None, with_extension);
        assert_eq!(
            l.lazy_urls(),
            opened_by_extensions(),
            "only the restorable background tabs and New Tabs, never the asleep or internal ones"
        );
        let history = l
            .lazy_opens()
            .into_iter()
            .find(|open| open.url == HISTORY_URL)
            .unwrap();
        assert_eq!(history.state.as_deref(), Some("SAVED-STATE"));
        for tab in [&l.saved.plain, &l.saved.history] {
            let bound = l
                .app
                .engine_tab(tab)
                .expect("the background tab reached the engine");
            assert!(
                l.engine.tab_info(bound).unwrap().discarded,
                "nothing loaded"
            );
            assert!(
                !l.engine
                    .calls()
                    .contains(&MockCall::Tab(bound, TabCommand::LoadIfNeeded))
            );
        }
        assert!(l.app.engine_tab(&l.saved.internal).is_none());
        assert!(l.app.engine_tab(&l.saved.asleep).is_none());
        assert!(l.app.engine_tab(&l.saved.front).is_some());
        assert!(l.app.engine_tab(&l.saved.blank).is_some());
        let expected = 2 + blank_rows(&l.saved);
        assert_eq!(opened(), expected as u64);
        l.app.reconcile();
        l.settle();
        assert_eq!(l.lazy_opens().len(), expected, "each is opened once");
    }

    #[test]
    fn restored_tabs_in_a_container_are_never_opened_unloaded() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let mut saved = saved_session(0);
        for tab in [saved.plain.clone(), saved.blank.clone()] {
            let tabs = Arc::make_mut(&mut saved.state.tabs);
            let listed = Arc::make_mut(tabs.get_mut(&tab).unwrap());
            listed.container_id = Some(
                ardia_state::profiles::default_containers(&listed.profile_id)[1]
                    .id
                    .clone(),
            );
        }
        let l = launch(saved, None, with_extension);
        assert!(!l.lazy_urls().contains(PLAIN_URL));
        assert!(l.lazy_urls().contains(HISTORY_URL));
        assert!(l.app.engine_tab(&l.saved.plain).is_none());
        assert!(l.app.engine_tab(&l.saved.blank).is_none());
        assert_eq!(l.lazy_opens().len(), 1 + blank_rows(&l.saved) - 1);
    }

    #[test]
    fn without_an_extension_restored_background_tabs_stay_out_of_the_engine() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(saved_session(0), None, |_| {});
        assert!(l.lazy_opens().is_empty());
        assert!(l.app.engine_tab(&l.saved.plain).is_none());
        assert!(l.app.engine_tab(&l.saved.history).is_none());
        assert!(l.app.engine_tab(&l.saved.blank).is_none());
        assert_eq!(l.list_calls(), 1, "the extensions are listed once");
        l.app.reconcile();
        l.settle();
        assert_eq!(l.list_calls(), 1);
    }

    #[test]
    fn a_host_without_lazy_tabs_never_opens_background_tabs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(saved_session(0), None, |engine| {
            with_extension(engine);
            engine.offer_lazy_tabs(false);
        });
        assert!(l.lazy_opens().is_empty());
        assert!(l.app.engine_tab(&l.saved.plain).is_none());
        assert_eq!(l.list_calls(), 0);
    }

    #[test]
    fn an_extension_installed_later_opens_the_background_tabs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(saved_session(0), None, |_| {});
        assert!(l.lazy_opens().is_empty());
        with_extension(&l.engine);
        l.app.extensions_changed();
        l.settle();
        assert_eq!(l.lazy_urls(), opened_by_extensions());
    }

    #[test]
    fn a_background_tab_opened_for_extensions_loads_once_when_selected() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(saved_session(0), None, with_extension);
        let bound = l.app.engine_tab(&l.saved.history).unwrap();
        l.app
            .dispatch_action(Action::ActivateTab {
                tab: l.saved.history.clone(),
            })
            .unwrap();
        l.settle();
        assert_eq!(l.app.engine_tab(&l.saved.history), Some(bound));
        assert!(
            l.engine
                .calls()
                .contains(&MockCall::Tab(bound, TabCommand::LoadIfNeeded))
        );
        assert!(!l.engine.tab_info(bound).unwrap().discarded);
        assert_eq!(l.lazy_opens().len(), 2 + blank_rows(&l.saved));
    }

    #[test]
    fn a_profile_known_to_have_extensions_opens_its_tabs_before_the_list_answers() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let saved = saved_session(0);
        let profile = saved
            .state
            .tab(saved.plain.as_str())
            .unwrap()
            .profile_id
            .clone();
        write_profiles(data.path(), &BTreeSet::from([profile.as_str().to_owned()])).unwrap();
        let l = launch(saved, Some(data.path()), |engine| {
            with_extension(engine);
            engine.gate().hold_services(&["ac_extensions_list"]);
        });
        assert!(
            l.engine
                .gate()
                .held()
                .iter()
                .any(|held| held.kind.service_name() == Some("ac_extensions_list"))
        );
        assert_eq!(l.lazy_urls(), opened_by_extensions());
    }

    #[test]
    fn the_list_answer_is_saved_for_the_next_launch() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let saved = saved_session(0);
        let profile = saved
            .state
            .tab(saved.plain.as_str())
            .unwrap()
            .profile_id
            .clone();
        let l = launch(saved, Some(data.path()), with_extension);
        assert_eq!(
            read_profiles(data.path()),
            BTreeSet::from([profile.as_str().to_owned()])
        );
        l.engine
            .set_service_handler("ac_extensions_list", |_, _| Ok(listing(Vec::new())));
        l.app.extensions_changed();
        l.settle();
        assert!(
            read_profiles(data.path()).is_empty(),
            "a removal is saved too"
        );
    }

    #[test]
    fn many_background_tabs_open_a_batch_per_pass_until_all_are_open() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(
            saved_session(BACKGROUND_OPENS_PER_PASS + 6),
            None,
            with_extension,
        );
        assert_eq!(
            l.lazy_opens().len(),
            l.saved.extra.len() + 2 + blank_rows(&l.saved)
        );
        for tab in &l.saved.extra {
            assert!(l.app.engine_tab(tab).is_some());
        }
    }

    #[test]
    fn refused_opens_go_on_past_a_batch_and_are_tried_once_each() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let l = launch(
            saved_session(BACKGROUND_OPENS_PER_PASS + 6),
            None,
            |engine| {
                with_extension(engine);
                engine.fail_lazy_tabs(true);
            },
        );
        assert!(l.lazy_opens().is_empty());
        assert_eq!(
            l.app.bridge.lock().background_tried.len(),
            l.saved.extra.len() + 2 + blank_rows(&l.saved),
            "every restorable background tab was tried, past the first batch"
        );
        assert_eq!(l.history_reads(), 1);
        for _ in 0..3 {
            l.app.reconcile();
            l.settle();
        }
        assert_eq!(l.history_reads(), 1, "a refused tab is not tried again");
        assert!(l.app.engine_tab(&l.saved.plain).is_none());
        assert!(l.app.engine_tab(&l.saved.history).is_none());
    }

    #[test]
    fn a_selected_new_tab_reaches_the_engine_at_launch_only_when_an_extension_could_see_it() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let with = launch_with(saved_session_in_front(0, ""), None, true, with_extension);
        assert!(
            with.app.engine_tab(&with.saved.front).is_some(),
            "the selected New Tab is a tab extensions can see"
        );
        let without = launch_with(saved_session_in_front(0, ""), None, true, |_| {});
        assert!(
            without.app.engine_tab(&without.saved.front).is_none(),
            "with no extension the New Tab waits as before"
        );
    }

    #[test]
    fn only_an_enabled_extension_other_than_ardia_scripts_counts() {
        let data = tempfile::tempdir().unwrap();
        let scripts =
            crate::user_scripts::scripts_dir(&std::fs::canonicalize(data.path()).unwrap())
                .join("extension")
                .to_string_lossy()
                .into_owned();
        let dir = Some(data.path());
        assert!(!has_user_extension(&listing(Vec::new()), dir));
        assert!(!has_user_extension(&json!({}), dir));
        assert!(!has_user_extension(
            &listing(vec![extension_row(false, "/opt/groups")]),
            dir
        ));
        assert!(!has_user_extension(
            &listing(vec![extension_row(true, &scripts)]),
            dir
        ));
        assert!(has_user_extension(
            &listing(vec![
                extension_row(true, &scripts),
                extension_row(true, "/opt/groups")
            ]),
            dir
        ));
        assert!(has_user_extension(
            &listing(vec![extension_row(true, "")]),
            None
        ));
    }

    #[test]
    fn the_saved_profiles_read_back_and_a_foreign_version_is_ignored() {
        let data = tempfile::tempdir().unwrap();
        assert!(read_profiles(data.path()).is_empty());
        let profiles = BTreeSet::from(["p-1".to_owned(), "p-2".to_owned()]);
        write_profiles(data.path(), &profiles).unwrap();
        assert_eq!(read_profiles(data.path()), profiles);
        std::fs::write(
            data.path().join(PROFILES_DOC),
            json!({ "version": 2, "profiles": ["p-1"] }).to_string(),
        )
        .unwrap();
        assert!(read_profiles(data.path()).is_empty());
        let leftovers: Vec<_> = std::fs::read_dir(data.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }
}
