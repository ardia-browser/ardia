use std::collections::HashSet;
use std::sync::Arc;

use ardia_engine::{
    BrowserEngine, EngineBackend, EngineError, EngineProfileId, EngineTabId, EngineWindowId,
    ExtensionHide, LazyTab, TabCommand,
};
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, TabId};

use crate::coordinator::AppCoordinator;

pub(crate) const EXTENSION_ACTIVATION: &str = "extension";
pub(crate) const REHIDDEN_ON_RESTORE: &str = "tabs_rehidden_on_restore";
pub(crate) const REHIDES_REFUSED: &str = "tab_rehides_refused";
pub(crate) const OPENED_UNLOADED: &str = "hidden_tabs_opened_unloaded_on_restore";

enum Rehide {
    Hidden,
    Pending,
    Refused,
    StillOpening,
}

fn outcome_of(answer: Result<ExtensionHide, EngineError>) -> Option<Rehide> {
    match answer {
        Ok(ExtensionHide { hidden: true, .. }) => Some(Rehide::Hidden),
        Ok(ExtensionHide { pending: true, .. }) => Some(Rehide::Pending),
        Ok(_) => Some(Rehide::Refused),
        Err(EngineError::Failed(message)) if message.contains("still opening") => {
            Some(Rehide::StillOpening)
        }
        Err(problem) if problem.is_gone() => None,
        Err(problem) => {
            log::info!("a restored hidden tab couldn't be hidden again: {problem}");
            Some(Rehide::Refused)
        }
    }
}

pub(crate) fn awaiting_rehide(state: &BrowserState) -> Vec<(TabId, String)> {
    state
        .tabs
        .values()
        .filter(|t| t.live.awaiting_rehide && t.live.hidden_by_extension)
        .filter_map(|t| t.hiding_extension.clone().map(|id| (t.id.clone(), id)))
        .collect()
}

fn in_view(state: &BrowserState, tab: &Tab) -> bool {
    state.in_pinned_container(tab.id.as_str())
        || state
            .window(tab.window_id.as_str())
            .is_some_and(|window| crate::reconcile::shown_tabs(state, window).contains(&tab.id))
}

pub(crate) fn opens_unloaded(state: &BrowserState, tab: &Tab) -> bool {
    tab.live.awaiting_rehide && tab.live.hidden_by_extension && !in_view(state, tab)
}

fn can_open_unloaded(engine: &dyn BrowserEngine) -> bool {
    engine.supports_lazy_tabs() || engine.backend() == EngineBackend::Mac
}

pub(crate) fn restorable(tab: &Tab) -> bool {
    !tab.url.is_empty()
        && !tab.is_incognito()
        && tab.container_id.is_none()
        && !ardia_ui::pages::is_internal(&tab.url)
}

impl AppCoordinator {
    pub(crate) fn rehide_restored_tabs(
        &self,
        state: &BrowserState,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        let waiting = awaiting_rehide(state);
        {
            let mut bridge = self.bridge.lock();
            bridge
                .rehides_sent
                .retain(|tab, _| waiting.iter().any(|(t, _)| t == tab));
            bridge
                .rehides_pending
                .retain(|tab| waiting.iter().any(|(t, _)| t == tab));
        }
        if waiting.is_empty() {
            return;
        }
        let in_view: HashSet<TabId> = crate::reconcile::hidden_tabs_in_view(state)
            .into_iter()
            .collect();
        let supported = engine.supports_hide_for_extension();
        for (tab, extension) in waiting {
            if in_view.contains(&tab) {
                self.show_restored_hidden_tab(&tab, engine.as_ref());
                continue;
            }
            if !supported {
                self.refuse_restored_hidden_tab(&tab, engine.as_ref());
                continue;
            }
            let Some(engine_tab) = self.engine_tab(&tab) else {
                self.open_restored_hidden_tab(state, &tab, engine);
                continue;
            };
            if self.bridge.lock().rehides_sent.get(&tab) == Some(&engine_tab) {
                continue;
            }
            match outcome_of(engine.hide_for_extension(engine_tab, &extension)) {
                Some(Rehide::Hidden) => {
                    self.bridge
                        .lock()
                        .rehides_sent
                        .insert(tab.clone(), engine_tab);
                    ardia_telemetry::counts::count(REHIDDEN_ON_RESTORE);
                    self.dispatch_quietly(Action::UpdatePage {
                        tab,
                        update: PageUpdate {
                            hidden_by_extension: Some(true),
                            hiding_extension: Some(extension),
                            ..PageUpdate::default()
                        },
                    });
                }
                Some(Rehide::Pending) => {
                    let mut bridge = self.bridge.lock();
                    bridge.rehides_sent.insert(tab.clone(), engine_tab);
                    bridge.rehides_pending.insert(tab);
                }
                Some(Rehide::Refused) => self.refuse_restored_hidden_tab(&tab, engine.as_ref()),
                Some(Rehide::StillOpening) | None => {}
            }
        }
    }

    fn open_restored_hidden_tab(
        &self,
        state: &BrowserState,
        tab: &TabId,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        if self.bridge.lock().pending_restores.contains_key(tab) {
            return;
        }
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !can_open_unloaded(engine.as_ref()) || !restorable(listed) {
            self.refuse_restored_hidden_tab(tab, engine.as_ref());
            return;
        }
        let Some(engine_window) = self.engine_window(&listed.window_id) else {
            return;
        };
        let Some(profile) = self.resolve_profile(&listed.profile_id) else {
            return;
        };
        if self.engine_profile(&listed.profile_id) != Some(profile) {
            return;
        }
        if let Some(key) = listed.page.pending_restore() {
            self.restore_through_engine(tab, key, &listed.profile_id, engine);
            return;
        }
        if self.restore_saved_history(listed, engine) {
            return;
        }
        self.finish_unloaded_restore(tab, listed, engine, engine_window, profile, None);
    }

    pub(crate) fn finish_unloaded_restore(
        &self,
        tab: &TabId,
        listed: &Tab,
        engine: &Arc<dyn BrowserEngine>,
        engine_window: EngineWindowId,
        profile: EngineProfileId,
        state: Option<&str>,
    ) -> Option<EngineTabId> {
        let opened = self.open_unloaded(tab, listed, engine, engine_window, profile, state);
        match opened {
            Some(_) => ardia_telemetry::counts::count(OPENED_UNLOADED),
            None => self.refuse_restored_hidden_tab(tab, engine.as_ref()),
        }
        opened
    }

    pub(crate) fn open_unloaded(
        &self,
        tab: &TabId,
        listed: &Tab,
        engine: &Arc<dyn BrowserEngine>,
        engine_window: EngineWindowId,
        profile: EngineProfileId,
        state: Option<&str>,
    ) -> Option<EngineTabId> {
        let opened = if !restorable(listed) {
            Ok(None)
        } else if engine.supports_lazy_tabs() {
            engine
                .open_lazy_tab(
                    engine_window,
                    LazyTab {
                        url: ardia_state::omnibox::url::to_engine_url(&listed.url),
                        title: Some(listed.title.clone()).filter(|title| !title.is_empty()),
                        state: state.map(str::to_owned),
                        profile,
                    },
                )
                .map(Some)
        } else if let Some(state) = state.filter(|_| engine.backend() == EngineBackend::Mac) {
            engine.restore_tab(engine_window, Some(state), profile, false, None)
        } else {
            Ok(None)
        };
        match opened {
            Ok(Some(engine_tab)) => {
                self.bind_tab_in(tab, engine_tab, &listed.window_id, Some(profile));
                self.tag_for_restore(tab, engine_tab, &listed.profile_id, engine);
                self.mark_dirty();
                Some(engine_tab)
            }
            Ok(None) => None,
            Err(problem) => {
                log::info!("a restored tab couldn't be opened unloaded: {problem}");
                None
            }
        }
    }

    fn refuse_restored_hidden_tab(&self, tab: &TabId, engine: &dyn BrowserEngine) {
        ardia_telemetry::counts::count(REHIDES_REFUSED);
        self.show_restored_hidden_tab(tab, engine);
    }

    pub(crate) fn show_restored_hidden_tab(&self, tab: &TabId, engine: &dyn BrowserEngine) {
        let sent = {
            let mut bridge = self.bridge.lock();
            bridge.rehides_pending.remove(tab);
            bridge.rehides_sent.remove(tab)
        };
        if let Some(engine_tab) = sent.filter(|sent| Some(*sent) == self.engine_tab(tab))
            && engine.supports_show_hidden_by_extension()
        {
            let _ = engine.tab_command(engine_tab, TabCommand::ShowHiddenByExtension);
        }
        self.dispatch_quietly(Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                hidden_by_extension: Some(false),
                ..PageUpdate::default()
            },
        });
        self.mark_dirty();
    }

    pub(crate) fn is_awaiting_rehide(&self, tab: &TabId) -> bool {
        self.store()
            .snapshot()
            .tab(tab.as_str())
            .is_some_and(|t| t.live.awaiting_rehide)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::mock::MockCall;
    use ardia_engine::{EngineEvent, MockBrowserEngine};
    use ardia_state::actions::NewTab;
    use ardia_state::ids::IdGen;
    use ardia_state::persistence::session::{LoadOptions, SessionData, session_from_doc};
    use ardia_state::windows::WindowKind;
    use ardia_state::{BrowserStore, WindowId};
    use serde_json::Value;

    const T0: i64 = 1_795_000_000_000;

    fn pump_settled(app: &AppCoordinator) {
        for _ in 0..12 {
            if app.pump().rounds == 0 {
                break;
            }
        }
    }

    fn start(state: BrowserState) -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>) {
        let store = Arc::new(BrowserStore::in_memory(
            state,
            IdGen::with_launch("extension-hides"),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine.clone(),
            crate::coordinator::CoordinatorConfig {
                scratch: true,
                ..Default::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        pump_settled(&app);
        (app, engine)
    }

    fn fresh() -> BrowserState {
        BrowserState::from_session(SessionData::fresh(LoadOptions::default()), T0)
    }

    fn act(state: &mut BrowserState, ids: &IdGen, action: Action) -> ardia_state::actions::Outcome {
        state.apply(action, T0, ids).unwrap()
    }

    fn open_window(state: &mut BrowserState, ids: &IdGen) -> WindowId {
        act(
            state,
            ids,
            Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            },
        )
        .window
        .unwrap()
    }

    fn open_tab(state: &mut BrowserState, ids: &IdGen, window: &WindowId, url: &str) -> TabId {
        act(
            state,
            ids,
            Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some(url.into()),
                    ..NewTab::default()
                },
            },
        )
        .tab
        .unwrap()
    }

    fn reloaded(state: &BrowserState) -> BrowserState {
        let Value::Object(doc) = state.to_session_value() else {
            panic!("a session is an object");
        };
        let (data, _) = session_from_doc(doc, LoadOptions::default());
        BrowserState::from_session(data, T0)
    }

    struct Restored {
        app: Arc<AppCoordinator>,
        engine: Arc<MockBrowserEngine>,
        hidden: TabId,
        _profiles: tempfile::TempDir,
    }

    const HIDDEN_URL: &str = "https://hidden.example/";

    fn restored(
        backend: EngineBackend,
        history: Option<&str>,
        edit: impl FnOnce(&mut Tab),
        before_start: impl FnOnce(&MockBrowserEngine),
    ) -> Restored {
        let ids = IdGen::with_launch("saved");
        let mut state = fresh();
        let window = open_window(&mut state, &ids);
        let hidden = open_tab(&mut state, &ids, &window, HIDDEN_URL);
        open_tab(&mut state, &ids, &window, "https://front.example/");
        act(
            &mut state,
            &ids,
            Action::UpdatePage {
                tab: hidden.clone(),
                update: PageUpdate {
                    hidden_by_extension: Some(true),
                    hiding_extension: Some("stg".into()),
                    ..PageUpdate::default()
                },
            },
        );
        let mut state = reloaded(&state);
        let listed = state.tab(hidden.as_str()).unwrap();
        assert!(listed.live.hidden_by_extension && listed.live.awaiting_rehide);
        if let Some(listed) = Arc::make_mut(&mut state.tabs).get_mut(&hidden) {
            edit(Arc::make_mut(listed));
        }
        let profiles = tempfile::tempdir().unwrap();
        if let Some(history) = history {
            let file =
                crate::saved_history::history_file(&profiles.path().join("Default"), &hidden);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let saved = serde_json::json!({
                "version": 1,
                "state": history,
                "url": HIDDEN_URL,
                "generation": "g1",
            });
            std::fs::write(&file, saved.to_string()).unwrap();
        }
        let store = Arc::new(BrowserStore::in_memory(
            state,
            IdGen::with_launch("extension-hides"),
        ));
        let engine = Arc::new(MockBrowserEngine::started().reporting(backend));
        engine.set_profile_root(profiles.path().to_string_lossy());
        engine.set_service_handler("ac_tab_history_generation", |_, _| {
            Ok(serde_json::json!({ "generation": "g1" }))
        });
        engine.offer_lazy_tabs(true);
        before_start(&engine);
        let app = AppCoordinator::new(
            store,
            engine.clone(),
            crate::coordinator::CoordinatorConfig {
                scratch: true,
                ..Default::default()
            },
        );
        app.set_waker(|| {});
        app.start();
        let r = Restored {
            app,
            engine,
            hidden,
            _profiles: profiles,
        };
        r.settle();
        r
    }

    fn restored_with_a_hidden_tab(before_start: impl FnOnce(&MockBrowserEngine)) -> Restored {
        restored(EngineBackend::Mock, None, |_| {}, before_start)
    }

    impl Restored {
        fn settle(&self) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                pump_settled(&self.app);
                let parked = self.app.poll_parked();
                pump_settled(&self.app);
                let waiting = self.tab().live.awaiting_rehide
                    && self.app.engine_tab(&self.hidden).is_none()
                    && self
                        .app
                        .bridge
                        .lock()
                        .pending_restores
                        .contains_key(&self.hidden)
                    && self.engine.gate().held().is_empty();
                if (parked == 0 && !waiting) || std::time::Instant::now() > deadline {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        fn bound(&self) -> EngineTabId {
            self.app
                .engine_tab(&self.hidden)
                .expect("the restored hidden tab reached the engine")
        }

        fn rehides(&self) -> usize {
            self.engine
                .calls()
                .iter()
                .filter(|call| {
                    matches!(call, MockCall::Tab(_, TabCommand::HideForExtension { extension }) if extension == "stg")
                })
                .count()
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

        fn history_reads(&self) -> usize {
            self.engine
                .calls()
                .iter()
                .filter(|call| {
                    matches!(call, MockCall::Service { name, .. } if name == "ac_tab_history_generation")
                })
                .count()
        }

        fn shows(&self) -> usize {
            self.engine
                .calls()
                .iter()
                .filter(|call| matches!(call, MockCall::Tab(_, TabCommand::ShowHiddenByExtension)))
                .count()
        }

        fn tab(&self) -> Arc<Tab> {
            self.app
                .store()
                .snapshot()
                .tab(self.hidden.as_str())
                .cloned()
                .unwrap()
        }

        fn assert_shown_and_forgotten(&self) {
            let tab = self.tab();
            assert!(tab.listed(), "the tab is shown");
            assert!(!tab.live.awaiting_rehide);
            assert_eq!(tab.hiding_extension, None);
            assert!(
                !self
                    .app
                    .store()
                    .snapshot()
                    .to_session_value()
                    .to_string()
                    .contains("hidingExtension"),
                "the id is no longer saved"
            );
        }
    }

    struct Counts {
        consent: Option<ardia_telemetry::Consent>,
        seen: std::cell::RefCell<std::collections::HashMap<String, u64>>,
    }

    impl Counts {
        fn get(&self, name: &str) -> u64 {
            let mut seen = self.seen.borrow_mut();
            for (field, value) in ardia_telemetry::counts::take(self.consent.as_ref()) {
                *seen.entry(field).or_default() += value.as_u64().unwrap_or(0);
            }
            seen.get(name).copied().unwrap_or(0)
        }
    }

    fn counts() -> Counts {
        let consent = ardia_telemetry::consent_now();
        let _ = ardia_telemetry::counts::take(consent.as_ref());
        Counts {
            consent,
            seen: Default::default(),
        }
    }

    #[test]
    fn a_restored_hidden_tab_is_opened_unloaded_and_hidden_again_at_once_when_the_engine_can() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored_with_a_hidden_tab(|_| {});
        let bound = r.bound();
        let opened = r.lazy_opens();
        assert_eq!(opened.len(), 1, "only the hidden tab is opened that way");
        assert_eq!(opened[0].url, HIDDEN_URL);
        assert_eq!(opened[0].state, None, "no history was saved");
        assert!(r.engine.calls().contains(&MockCall::Tab(
            bound,
            TabCommand::HideForExtension {
                extension: "stg".into()
            }
        )));
        assert!(
            r.engine.tab_info(bound).unwrap().discarded,
            "nothing loaded"
        );
        let tab = r.tab();
        assert!(tab.live.hidden_by_extension && !tab.live.awaiting_rehide);
        assert!(!tab.listed());
        assert_eq!(tab.hiding_extension.as_deref(), Some("stg"));
        assert_eq!(r.shows(), 0);
        assert_eq!(counts.get(OPENED_UNLOADED), 1);
        assert_eq!(counts.get(REHIDDEN_ON_RESTORE), 1);
        assert_eq!(
            counts.get("tabs_hidden_by_extension"),
            0,
            "a re-hide is not a new hide"
        );
        r.app.reconcile();
        assert_eq!(r.lazy_opens().len(), 1);
        assert_eq!(r.rehides(), 1, "it is sent once");
    }

    #[test]
    fn a_lazily_opened_tab_carries_its_saved_history_and_is_never_restored_twice() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = restored(EngineBackend::Mock, Some("SAVED-STATE"), |_| {}, |_| {});
        let bound = r.bound();
        let opened = r.lazy_opens();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].state.as_deref(), Some("SAVED-STATE"));
        assert_eq!(r.history_reads(), 1);
        assert_eq!(r.rehides(), 1);
        r.app
            .dispatch_action(Action::ActivateTab {
                tab: r.hidden.clone(),
            })
            .unwrap();
        r.settle();
        assert_eq!(r.app.engine_tab(&r.hidden), Some(bound));
        assert_eq!(r.history_reads(), 1, "the history is read once");
        assert_eq!(r.lazy_opens().len(), 1, "and restored once");
        assert!(
            r.engine
                .calls()
                .contains(&MockCall::Tab(bound, TabCommand::LoadIfNeeded))
        );
        assert!(r.tab().listed());
    }

    #[test]
    fn a_restored_hidden_tab_kept_for_reopening_carries_that_state() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = restored(
            EngineBackend::Mock,
            None,
            |tab| tab.page.wake = Some("restore:kept-1".into()),
            |engine| {
                engine.set_service_handler("ac_tab_restore_take", |_, args| {
                    assert_eq!(args["key"], "kept-1");
                    Ok(serde_json::json!({ "state": "KEPT-STATE", "entry": 9 }))
                });
                engine
                    .set_service_handler("ac_tab_restore_forget", |_, _| Ok(serde_json::json!({})));
                engine.set_service_handler("ac_tab_restore_tag", |_, _| {
                    Ok(serde_json::json!({ "ok": true }))
                });
            },
        );
        r.bound();
        let opened = r.lazy_opens();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].state.as_deref(), Some("KEPT-STATE"));
        assert_eq!(r.rehides(), 1);
        assert!(r.tab().page.pending_restore().is_none());
    }

    #[test]
    fn a_mac_restores_a_hidden_tab_with_saved_history_unloaded_and_hides_it_again() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = restored(
            EngineBackend::Mac,
            Some(r#"["https://before.example/","https://hidden.example/"]"#),
            |_| {},
            |engine| engine.offer_lazy_tabs(false),
        );
        let bound = r.bound();
        assert!(r.lazy_opens().is_empty());
        assert_eq!(r.engine.navigation_entries(bound).unwrap().len(), 2);
        assert!(
            !r.engine
                .calls()
                .contains(&MockCall::Tab(bound, TabCommand::LoadIfNeeded)),
            "it isn't asked to load"
        );
        assert_eq!(r.rehides(), 1);
        assert!(r.tab().live.hidden_by_extension && !r.tab().listed());
    }

    fn assert_refused(r: &Restored, counts: &Counts) {
        r.assert_shown_and_forgotten();
        assert_eq!(counts.get(REHIDES_REFUSED), 1);
        assert_eq!(counts.get(REHIDDEN_ON_RESTORE), 0);
    }

    #[test]
    fn a_mac_without_saved_history_shows_the_restored_tab() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Mac,
            None,
            |_| {},
            |engine| engine.offer_lazy_tabs(false),
        );
        assert_refused(&r, &counts);
        assert!(r.app.engine_tab(&r.hidden).is_none());
        assert_eq!(r.rehides(), 0);
    }

    #[test]
    fn a_host_without_lazy_tabs_shows_the_restored_tab_instead_of_waiting() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Linux,
            Some("SAVED-STATE"),
            |_| {},
            |engine| engine.offer_lazy_tabs(false),
        );
        assert_refused(&r, &counts);
        assert_eq!(r.history_reads(), 0);
    }

    #[test]
    fn a_restored_hidden_internal_page_is_shown() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Mock,
            None,
            |tab| tab.url = "ardia://bookmarks/".into(),
            |_| {},
        );
        assert_refused(&r, &counts);
        assert!(r.lazy_opens().is_empty());
    }

    #[test]
    fn a_restored_hidden_private_tab_is_shown() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Mock,
            None,
            |tab| {
                tab.profile_id = ardia_state::ProfileId::incognito(
                    &tab.window_id,
                    &ardia_state::ProfileId::default_profile(),
                )
            },
            |_| {},
        );
        assert_refused(&r, &counts);
        assert!(r.lazy_opens().is_empty());
    }

    #[test]
    fn a_restored_hidden_tab_in_a_container_is_shown() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Mock,
            None,
            |tab| {
                tab.container_id = Some(
                    ardia_state::profiles::default_containers(&tab.profile_id)[1]
                        .id
                        .clone(),
                )
            },
            |_| {},
        );
        assert_refused(&r, &counts);
        assert!(r.lazy_opens().is_empty());
    }

    #[test]
    fn a_lazy_open_the_engine_refuses_shows_the_restored_tab() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored(
            EngineBackend::Mock,
            None,
            |_| {},
            |engine| engine.fail_lazy_tabs(true),
        );
        assert_refused(&r, &counts);
        assert!(r.app.engine_tab(&r.hidden).is_none());
    }

    #[test]
    fn a_pending_rehide_keeps_the_tab_hidden_until_the_engine_settles_it() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored_with_a_hidden_tab(|engine| {
            engine.answer_hide_for_extension(Some(ExtensionHide {
                hidden: false,
                pending: true,
            }))
        });
        let bound = r.bound();
        assert_eq!(r.rehides(), 1);
        let tab = r.tab();
        assert!(tab.live.hidden_by_extension && tab.live.awaiting_rehide);
        r.app.reconcile();
        assert_eq!(r.rehides(), 1, "a pending hide is not sent again");
        r.engine.emit(EngineEvent::HiddenByExtensionChanged {
            tab: bound,
            hidden: true,
            extension: Some("stg".into()),
        });
        r.settle();
        let tab = r.tab();
        assert!(tab.live.hidden_by_extension && !tab.live.awaiting_rehide);
        assert_eq!(tab.hiding_extension.as_deref(), Some("stg"));
        assert_eq!(counts.get(REHIDDEN_ON_RESTORE), 1);
        assert_eq!(counts.get(REHIDES_REFUSED), 0);
    }

    #[test]
    fn a_pending_rehide_the_engine_drops_shows_the_tab() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored_with_a_hidden_tab(|engine| {
            engine.answer_hide_for_extension(Some(ExtensionHide {
                hidden: false,
                pending: true,
            }));
        });
        let bound = r.bound();
        assert_eq!(r.rehides(), 1);
        assert!(!r.tab().listed(), "pending keeps it hidden");
        r.engine.emit(EngineEvent::HiddenByExtensionChanged {
            tab: bound,
            hidden: false,
            extension: None,
        });
        r.settle();
        assert_refused(&r, &counts);
    }

    #[test]
    fn a_refused_rehide_shows_the_tab_and_forgets_the_extension() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored_with_a_hidden_tab(|engine| {
            engine.answer_hide_for_extension(Some(ExtensionHide::default()))
        });
        assert_eq!(r.rehides(), 1);
        assert_refused(&r, &counts);
    }

    #[test]
    fn an_engine_that_cannot_hide_again_shows_restored_hidden_tabs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let r = restored_with_a_hidden_tab(|engine| engine.lack_hide_for_extension(true));
        assert_eq!(r.rehides(), 0);
        assert!(r.lazy_opens().is_empty());
        assert_refused(&r, &counts);
        assert_eq!(r.shows(), 0, "the engine never hid it");
    }

    #[test]
    fn a_lazily_opened_hidden_tab_put_on_screen_loads_and_is_shown() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = restored_with_a_hidden_tab(|_| {});
        let bound = r.bound();
        assert!(r.engine.tab_info(bound).unwrap().hidden_by_extension);
        r.app
            .dispatch_action(Action::ActivateTab {
                tab: r.hidden.clone(),
            })
            .unwrap();
        r.settle();
        assert!(
            r.engine
                .calls()
                .contains(&MockCall::Tab(bound, TabCommand::ShowHiddenByExtension))
        );
        assert!(
            r.engine
                .calls()
                .contains(&MockCall::Tab(bound, TabCommand::LoadIfNeeded))
        );
        let info = r.engine.tab_info(bound).unwrap();
        assert!(!info.discarded, "the page loads once it is on screen");
        assert!(!info.hidden_by_extension);
        r.assert_shown_and_forgotten();
        assert_eq!(r.lazy_opens().len(), 1);
    }

    fn held_on_its_history() -> Restored {
        let r = restored(
            EngineBackend::Mock,
            Some("SAVED-STATE"),
            |_| {},
            |engine| engine.gate().hold_services(&["ac_tab_history_generation"]),
        );
        assert!(
            r.app.engine_tab(&r.hidden).is_none(),
            "its history is still being read"
        );
        assert!(r.tab().live.awaiting_rehide && !r.tab().listed());
        r
    }

    #[test]
    fn switching_to_a_restored_hidden_tab_shows_it_without_hiding_it_again() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = held_on_its_history();
        r.app
            .dispatch_action(Action::ActivateTab {
                tab: r.hidden.clone(),
            })
            .unwrap();
        r.settle();
        r.assert_shown_and_forgotten();
        r.engine.gate().release_all();
        r.settle();
        assert_eq!(r.rehides(), 0);
        assert!(r.lazy_opens().is_empty(), "a shown tab loads as usual");
    }

    #[test]
    fn show_hidden_tabs_shows_a_restored_tab_that_has_no_engine_tab() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let r = held_on_its_history();
        ardia_ui::UiHost::show_hidden_tabs(&*r.app, vec![r.hidden.clone()]);
        r.settle();
        r.assert_shown_and_forgotten();
        r.engine.gate().release_all();
        r.settle();
        assert_eq!(r.rehides(), 0);
    }

    struct TwoWindows {
        app: Arc<AppCoordinator>,
        engine: Arc<MockBrowserEngine>,
        first: WindowId,
        early: TabId,
        second: WindowId,
    }

    fn two_windows() -> TwoWindows {
        let ids = IdGen::with_launch("two");
        let mut state = fresh();
        let first = open_window(&mut state, &ids);
        let early = open_tab(&mut state, &ids, &first, "https://early.example/");
        let late = open_tab(&mut state, &ids, &first, "https://late.example/");
        let (app, engine) = start(state);
        app.dispatch_action(Action::ActivateTab { tab: early.clone() })
            .unwrap();
        pump_settled(&app);
        app.dispatch_action(Action::ActivateTab { tab: late })
            .unwrap();
        pump_settled(&app);
        let second = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        pump_settled(&app);
        assert_eq!(app.store().snapshot().focus_order.first(), Some(&second));
        app.take_effects();
        TwoWindows {
            app,
            engine,
            first,
            early,
            second,
        }
    }

    fn focuses(effects: &[crate::coordinator::ShellEffect], window: &WindowId) -> bool {
        effects.iter().any(|effect| {
            matches!(effect, crate::coordinator::ShellEffect::FocusWindow { window: focused } if focused == window)
        })
    }

    #[test]
    fn an_extension_switches_tabs_in_its_window_without_focusing_it() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let _sharing = crate::telemetry::test_client::start_isolated(true);
        let counts = counts();
        let TwoWindows {
            app,
            engine,
            first,
            early,
            second,
        } = two_windows();
        let bound = app.engine_tab(&early).expect("the tab was shown once");
        engine.emit(EngineEvent::ActivationRequested {
            tab: bound,
            reason: EXTENSION_ACTIVATION.into(),
            from_other_app: false,
        });
        pump_settled(&app);
        let state = app.store().snapshot();
        assert_eq!(
            state.window(first.as_str()).unwrap().active_tab(),
            Some(&early)
        );
        assert_eq!(state.focus_order.first(), Some(&second), "focus stays put");
        assert!(!focuses(&app.take_effects(), &first));
        assert_eq!(counts.get("tabs_activated_by_extension"), 1);
    }

    #[test]
    fn other_activation_requests_still_focus_the_window() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let TwoWindows {
            app,
            engine,
            first,
            early,
            ..
        } = two_windows();
        let bound = app.engine_tab(&early).expect("the tab was shown once");
        engine.emit(EngineEvent::ActivationRequested {
            tab: bound,
            reason: String::new(),
            from_other_app: false,
        });
        pump_settled(&app);
        assert_eq!(app.store().snapshot().focus_order.first(), Some(&first));
        assert!(focuses(&app.take_effects(), &first));
    }

    #[test]
    fn an_extension_switching_to_a_hidden_tab_shows_it() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let TwoWindows {
            app,
            engine,
            first,
            early,
            ..
        } = two_windows();
        let bound = app.engine_tab(&early).expect("the tab was shown once");
        engine.simulate_hidden_by(bound, true, Some("stg")).unwrap();
        pump_settled(&app);
        assert!(!app.store().snapshot().tab(early.as_str()).unwrap().listed());
        engine.emit(EngineEvent::ActivationRequested {
            tab: bound,
            reason: EXTENSION_ACTIVATION.into(),
            from_other_app: false,
        });
        pump_settled(&app);
        let state = app.store().snapshot();
        assert_eq!(
            state.window(first.as_str()).unwrap().active_tab(),
            Some(&early)
        );
        assert!(state.tab(early.as_str()).unwrap().listed());
        assert!(!engine.tab_info(bound).unwrap().hidden_by_extension);
    }
}
