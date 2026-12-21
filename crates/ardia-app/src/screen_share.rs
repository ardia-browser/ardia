use std::collections::{HashMap, HashSet};

use ardia_engine::{EngineEvent, EngineTabId, EngineWindowId, TabAction};
use ardia_state::TabId;
use ardia_state::model::PageEngine;
use ardia_ui::host_data::HostTopics;
use ardia_ui::media::share::{DisplayRequest, TabShare};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;

mod bar;
mod popups;

const MAX_POPUP_NESTING: usize = 8;

#[derive(Clone, Copy, Debug)]
struct PopupOrigin {
    home: EngineWindowId,
    opener: Option<EngineTabId>,
    profile: Option<ardia_engine::EngineProfileId>,
}

#[derive(Debug, Default)]
pub struct ShareState {
    pub(crate) requests: HashMap<TabId, DisplayRequest>,
    popups: HashMap<EngineTabId, PopupOrigin>,
    shares: HashMap<EngineTabId, TabShare>,
    next_share_id: u64,
    capturing: HashSet<EngineTabId>,
    previews: HashMap<TabId, (std::sync::Arc<gpui::Image>, std::time::Instant)>,
    previewing: HashSet<TabId>,
}

pub const TAB_PREVIEW_REFRESH: std::time::Duration = std::time::Duration::from_millis(5000);
pub const TAB_PREVIEW_DEADLINE: std::time::Duration = std::time::Duration::from_millis(4000);
pub const TAB_PREVIEW_TTL: std::time::Duration = std::time::Duration::from_secs(60);
pub const MAX_TAB_PREVIEWS: usize = 64;

impl ShareState {
    pub(crate) fn forget_tab(&mut self, tab: &TabId, page: Option<EngineTabId>) -> bool {
        self.previews.remove(tab);
        self.previewing.remove(tab);
        if let Some(page) = page {
            self.shares.remove(&page);
            self.capturing.remove(&page);
        }
        self.drop_request(tab)
    }

    pub(crate) fn drop_request(&mut self, tab: &TabId) -> bool {
        self.requests.remove(tab).is_some() && self.requests.is_empty()
    }

    pub(crate) fn prune_previews(
        &mut self,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) {
        self.previews.retain(|tab, (_, at)| {
            now.saturating_duration_since(*at) < TAB_PREVIEW_TTL
                && open.is_none_or(|state| state.tab(tab.as_str()).is_some())
        });
    }

    pub(crate) fn store_preview(
        &mut self,
        tab: TabId,
        image: std::sync::Arc<gpui::Image>,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) {
        self.prune_previews(open, now);
        if open.is_some_and(|state| state.tab(tab.as_str()).is_none()) {
            return;
        }
        if let Some((existing, at)) = self.previews.get_mut(&tab)
            && existing.id() == image.id()
            && existing.bytes == image.bytes
        {
            *at = now;
            return;
        }
        self.previews.insert(tab, (image, now));
        while self.previews.len() > MAX_TAB_PREVIEWS {
            let Some(oldest) = self
                .previews
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.previews.remove(&oldest);
        }
    }

    pub(crate) fn admit_preview(
        &mut self,
        tab: &TabId,
        state: &ardia_state::BrowserState,
        now: std::time::Instant,
    ) -> (Option<std::sync::Arc<gpui::Image>>, bool) {
        self.prune_previews(Some(state), now);
        let known = self.previews.get(tab).cloned();
        let capture = state.tab(tab.as_str()).is_some()
            && known
                .as_ref()
                .is_none_or(|(_, at)| now.saturating_duration_since(*at) >= TAB_PREVIEW_REFRESH)
            && self.previewing.insert(tab.clone());
        (known.map(|(image, _)| image), capture)
    }

    pub(crate) fn complete_preview(
        &mut self,
        tab: TabId,
        image: Option<std::sync::Arc<gpui::Image>>,
        open: Option<&ardia_state::BrowserState>,
        now: std::time::Instant,
    ) {
        self.previewing.remove(&tab);
        if let Some(image) = image {
            self.store_preview(tab, image, open, now);
        }
    }
}
const SHARE_END_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);
pub(crate) const ENGINE_OPENED_POPUP: &str = "popup_window";

fn origin_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
        .filter(|o| o != "null")
        .unwrap_or_default()
}

fn shown_in_its_window(state: &ardia_state::BrowserState, tab: &TabId) -> bool {
    state.tab(tab.as_str()).is_some_and(|listed| {
        state
            .window(listed.window_id.as_str())
            .is_some_and(|window| window.profile_id == listed.profile_id)
    })
}

impl AppCoordinator {
    pub(crate) fn note_capture_activity(&self, bridge: &crate::coordinator::Bridge, started: bool) {
        use std::sync::atomic::Ordering;
        if started {
            self.capture_possible.store(true, Ordering::Release);
        } else if self.capture_possible.load(Ordering::Relaxed)
            && bridge.share.capturing.is_empty()
            && !bridge
                .tab_runtime
                .values()
                .any(|runtime| runtime.capturing())
        {
            self.capture_possible.store(false, Ordering::Release);
        }
    }

    pub(crate) fn note_share_event(&self, event: &EngineEvent) {
        match event {
            EngineEvent::MediaAccessChanged { tab, access } => {
                self.capture_changed(*tab, access.screen);
                if let Some(captured) = access
                    .shared_tab
                    .filter(|_| access.screen)
                    .and_then(|shared| self.state_tab(shared))
                {
                    self.record_tab_share(*tab, captured);
                }
            }
            EngineEvent::TabWillClose { tab } => self.forget_share_page(*tab),
            EngineEvent::TabInserted {
                window,
                tab,
                opener,
                disposition,
            } if disposition == ENGINE_OPENED_POPUP => {
                self.note_share_popup(*tab, *window, *opener)
            }
            _ => {}
        }
    }

    pub(crate) fn tab_preview_for(&self, tab: &TabId) -> Option<std::sync::Arc<gpui::Image>> {
        let state = self.store.snapshot();
        let now = std::time::Instant::now();
        let (known, capture) = self.bridge.lock().share.admit_preview(tab, &state, now);
        if capture {
            self.capture_tab_preview(tab.clone());
        }
        known
    }

    fn capture_tab_preview(&self, tab: TabId) {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(&tab), self.engine()) else {
            self.bridge.lock().share.previewing.remove(&tab);
            return;
        };
        let reply = engine.devtools_call(
            engine_tab,
            "Page.captureScreenshot",
            Some(json!({ "format": "jpeg", "quality": 70, "optimizeForSpeed": true })),
            TAB_PREVIEW_DEADLINE,
        );
        let me = self.weak();
        self.spawn(async move {
            let answer = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            let image = answer
                .ok()
                .and_then(|value| value.get("data").and_then(Value::as_str).map(str::to_owned))
                .and_then(|data| {
                    use base64::Engine as _;
                    base64::engine::general_purpose::STANDARD.decode(data).ok()
                })
                .map(|bytes| {
                    std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes))
                });
            let stored = image.is_some();
            let state = me.store.snapshot();
            me.bridge.lock().share.complete_preview(
                tab,
                image,
                Some(&state),
                std::time::Instant::now(),
            );
            if stored {
                me.signal.emit(HostTopics::PAGE);
            }
        });
    }

    pub(crate) fn display_request_for(&self, tab: &TabId) -> Option<DisplayRequest> {
        self.bridge.lock().share.requests.get(tab).cloned()
    }

    pub(crate) fn answer_display_request(
        &self,
        tab: &TabId,
        shown: Option<&str>,
        source: Option<String>,
    ) {
        let idle = {
            let mut bridge = self.bridge.lock();
            let current = bridge
                .share
                .requests
                .get(tab)
                .is_some_and(|held| shown.is_none_or(|id| held.id == id));
            if !current {
                return;
            }
            bridge.share.drop_request(tab)
        };
        if idle {
            crate::screen_capture::clear_thumbs();
        }
        let source = source
            .filter(|s| !s.is_empty())
            .filter(|s| crate::screen_capture::may_capture(s, self.hidden_instance()));
        crate::webkit::permissions::answer_display(tab, source.as_deref());
        self.signal.emit(HostTopics::PAGE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::TabCommand;
    use ardia_state::actions::Action;

    fn share_test_app() -> (
        crate::control_scope::Entered,
        std::sync::Arc<AppCoordinator>,
        std::sync::Arc<ardia_engine::MockBrowserEngine>,
        TabId,
    ) {
        let scope = crate::control_scope::ControlScope::isolated();
        let store = std::sync::Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("shares"),
        ));
        let engine = std::sync::Arc::new(ardia_engine::MockBrowserEngine::started());
        let shared: std::sync::Arc<dyn ardia_engine::BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(store, shared, crate::CoordinatorConfig::default());
        app.set_waker(|| {});
        app.start();
        pump_share(&app);
        let tab = app
            .store
            .snapshot()
            .tabs
            .keys()
            .next()
            .cloned()
            .expect("initial tab");
        app.dispatch_quietly(ardia_state::actions::Action::UpdatePage {
            tab: tab.clone(),
            update: ardia_state::PageUpdate {
                url: Some("https://meet.example/call".into()),
                ..Default::default()
            },
        });
        (scope, app, engine, tab)
    }

    fn pump_share(app: &AppCoordinator) {
        for _ in 0..24 {
            if app.pump().rounds == 0 && app.poll_parked() == 0 {
                break;
            }
        }
    }

    #[test]
    fn tab_previews_prune_closed_expired_and_excess_entries_and_reuse_identical_bytes() {
        let mut share = ShareState::default();
        let start = std::time::Instant::now();
        let make = |b: u8| {
            std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Jpeg,
                vec![b, 2, 3],
            ))
        };
        for i in 0..(MAX_TAB_PREVIEWS + 8) {
            share.store_preview(
                TabId::from(format!("tab-{i}")),
                make((i % 250) as u8),
                None,
                start + std::time::Duration::from_millis(i as u64),
            );
        }
        assert_eq!(share.previews.len(), MAX_TAB_PREVIEWS);
        assert!(!share.previews.contains_key(&TabId::from("tab-0")));

        let kept = TabId::from(format!("tab-{}", MAX_TAB_PREVIEWS + 4));
        let before = std::sync::Arc::clone(&share.previews.get(&kept).expect("kept").0);
        share.store_preview(
            kept.clone(),
            make(((MAX_TAB_PREVIEWS + 4) % 250) as u8),
            None,
            start + std::time::Duration::from_secs(6),
        );
        let after = std::sync::Arc::clone(&share.previews.get(&kept).expect("still kept").0);
        assert!(std::sync::Arc::ptr_eq(&before, &after));

        let requester = TabId::from("tab-req");
        share.requests.insert(
            requester.clone(),
            DisplayRequest {
                id: "req-1".into(),
                origin: "https://meet.example".into(),
                frame_origin: "https://meet.example".into(),
            },
        );
        assert!(!share.forget_tab(&kept, None));
        assert!(!share.previews.contains_key(&kept));
        assert!(!share.previews.is_empty());

        assert!(share.forget_tab(&requester, None));
        assert!(!share.requests.contains_key(&requester));
        assert!(
            !share.previews.is_empty(),
            "ending the last display request leaves tab previews alone"
        );
        share.previews.clear();

        share.store_preview(TabId::from("tab-ttl"), make(99), None, start);
        share.prune_previews(
            None,
            start + TAB_PREVIEW_TTL + std::time::Duration::from_secs(10),
        );
        assert!(share.previews.is_empty());
    }

    fn huddle_popup(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        opener: &TabId,
    ) -> ardia_engine::EngineTabId {
        let home = app
            .engine_window(&app.window_of(opener).expect("the opener's window"))
            .expect("the opener's engine window");
        let opener_page = app.engine_tab(opener).expect("the opener's page");
        let popup = engine
            .simulate_link_tab(home, opener_page, "popup")
            .expect("a popup");
        pump_share(app);
        load_popup(app, engine, popup, "https://huddle.example/room");
        popup
    }

    fn load_popup(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        popup: ardia_engine::EngineTabId,
        url: &str,
    ) {
        ardia_engine::BrowserEngine::tab_command(
            engine,
            popup,
            TabCommand::LoadUrl {
                url: url.into(),
                user_initiated: false,
            },
        )
        .expect("load");
        pump_share(app);
    }

    fn second_tab(app: &AppCoordinator, url: &str) -> TabId {
        let window = app
            .store
            .snapshot()
            .windows
            .keys()
            .next()
            .cloned()
            .expect("a window");
        let before: HashSet<TabId> = app.store.snapshot().tabs.keys().cloned().collect();
        app.dispatch_quietly(Action::NewTab {
            window,
            tab: ardia_state::actions::NewTab {
                url: Some(url.into()),
                ..Default::default()
            },
        });
        pump_share(app);
        let added = app
            .store
            .snapshot()
            .tabs
            .keys()
            .find(|tab| !before.contains(*tab))
            .cloned()
            .expect("the new tab");
        app.dispatch_quietly(Action::UpdatePage {
            tab: added.clone(),
            update: ardia_state::PageUpdate {
                url: Some(url.into()),
                ..Default::default()
            },
        });
        added
    }

    fn stopped(engine: &ardia_engine::MockBrowserEngine, page: ardia_engine::EngineTabId) -> bool {
        engine.calls().into_iter().any(|call| {
            matches!(
                call,
                ardia_engine::mock::MockCall::TabAction(tab, TabAction::StopCapture) if tab == page
            )
        })
    }

    #[test]
    fn a_tab_the_engine_reports_as_shared_gets_the_share_bar() {
        let (_scope, app, engine, tab) = share_test_app();
        let other = second_tab(&app, "https://docs.example/");
        let tab_page = app.engine_tab(&tab).expect("the capturer's page");
        engine
            .simulate_capture(tab_page, true, None)
            .expect("capture");
        pump_share(&app);
        assert!(
            app.share_bar_for(&other).is_none(),
            "no bar before the engine names the shared tab"
        );

        shares_a_tab(&app, &engine, tab_page, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the shared tab's bar");
        assert_eq!(capturer, tab);
        assert_eq!(shown.captured, other);

        app.stop_sharing(&capturer, &shown);
        assert!(stopped(&engine, tab_page));
    }

    #[test]
    fn a_share_moved_to_another_tab_moves_the_bar_and_a_repeated_report_keeps_a_dismissal() {
        let (_scope, app, engine, tab) = share_test_app();
        let first = second_tab(&app, "https://docs.example/");
        let second = second_tab(&app, "https://slides.example/");
        let tab_page = app.engine_tab(&tab).expect("the capturer's page");
        shares_a_tab(&app, &engine, tab_page, &first);
        let (capturer, shown) = app.share_bar_for(&first).expect("the first tab's bar");
        app.dismiss_share_bar(&capturer, &shown, &first);
        shares_a_tab(&app, &engine, tab_page, &first);
        assert!(
            app.share_bar_for(&first).is_none(),
            "a repeated report keeps the dismissal"
        );

        shares_a_tab(&app, &engine, tab_page, &second);
        let (_, moved) = app.share_bar_for(&second).expect("the second tab's bar");
        assert_eq!(moved.captured, second);
        let (_, elsewhere) = app
            .share_bar_for(&first)
            .expect("the first tab now shows the moved share");
        assert_eq!(elsewhere.captured, second);
    }

    #[test]
    fn a_huddle_popup_the_engine_reports_as_sharing_a_tab_gets_the_share_bar() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        let tab_page = app.engine_tab(&tab).expect("the opener's page");
        shares_a_tab(&app, &engine, popup, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the shared tab's bar");
        assert_eq!(shown.captured, other);

        app.stop_sharing(&capturer, &shown);
        assert!(stopped(&engine, popup));
        assert!(!stopped(&engine, tab_page));
    }

    #[test]
    fn a_window_or_screen_share_or_an_unknown_tab_shows_no_bar() {
        let (_scope, app, engine, tab) = share_test_app();
        let other = second_tab(&app, "https://docs.example/");
        let tab_page = app.engine_tab(&tab).expect("the capturer's page");
        let unknown = EngineTabId::from_raw(9_999).expect("an id");
        engine
            .simulate_capture(tab_page, true, None)
            .expect("a window share");
        engine
            .simulate_capture(tab_page, true, Some(unknown))
            .expect("a tab Ardia doesn't list");
        pump_share(&app);
        assert!(app.share_bar_for(&other).is_none());
        assert!(app.share_bar_for(&tab).is_none());
    }

    #[test]
    fn a_popup_capture_keeps_its_host_while_the_successor_tab_has_no_page_yet() {
        use ardia_ui::host::UiHost as _;
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        engine.simulate_capture(popup, true, None).expect("capture");
        pump_share(&app);
        let opener_page = app.engine_tab(&tab).expect("the opener's page");
        app.bridge.lock().tabs.remove_right(&opener_page);
        app.reconcile();
        assert!(!stopped(&engine, popup));
        assert_eq!(
            app.tab_capture(&tab),
            Some(ardia_ui::host_data::CaptureBadge::Screen)
        );
    }

    fn switch_home_profile(app: &AppCoordinator, tab: &TabId) {
        let window = app.window_of(tab).expect("the opener's window");
        let work = ardia_state::ProfileId::new("work");
        app.dispatch_quietly(Action::CreateProfileAs {
            id: work.clone(),
            name: "Work".into(),
            color: None,
            icon: None,
        });
        app.dispatch_quietly(Action::SwitchProfile {
            window,
            profile: work,
        });
        pump_share(app);
    }

    #[test]
    fn a_popup_capture_no_tab_can_show_keeps_running() {
        use ardia_ui::host::UiHost as _;
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        engine.simulate_capture(popup, true, None).expect("capture");
        pump_share(&app);
        let home = app
            .engine_window(&app.window_of(&tab).expect("the opener's window"))
            .expect("the opener's engine window");
        let opener_page = app.engine_tab(&tab).expect("the opener's page");

        switch_home_profile(&app, &tab);
        assert!(app.tab_capture(&tab).is_none());
        {
            let mut bridge = app.bridge.lock();
            bridge.tabs.remove_right(&opener_page);
            bridge.windows.remove_right(&home);
        }
        app.reconcile();
        assert!(!stopped(&engine, popup));
    }

    fn switched(engine: &ardia_engine::MockBrowserEngine) -> bool {
        engine.calls().into_iter().any(|call| {
            matches!(
                call,
                ardia_engine::mock::MockCall::TabAction(
                    _,
                    TabAction::ShareThisTabInsteadFor { .. }
                )
            )
        })
    }

    fn shares_a_tab(
        app: &AppCoordinator,
        engine: &ardia_engine::MockBrowserEngine,
        page: EngineTabId,
        shared: &TabId,
    ) {
        let shared_page = app.engine_tab(shared).expect("the shared tab's page");
        engine
            .simulate_capture(page, true, Some(shared_page))
            .expect("the engine names the shared tab");
        pump_share(app);
    }

    #[test]
    fn a_popup_opened_by_a_popup_window_shows_its_share_where_the_outer_popups_would() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let home = app
            .engine_window(&app.window_of(&tab).expect("the opener's window"))
            .expect("the opener's engine window");
        let nested = engine
            .simulate_link_tab(home, popup, ENGINE_OPENED_POPUP)
            .expect("a popup opened by the popup");
        pump_share(&app);
        assert!(
            app.state_tab(nested).is_none(),
            "a nested popup isn't listed"
        );
        let other = second_tab(&app, "https://other.example/");
        app.dispatch_quietly(Action::ActivateTab { tab: other.clone() });

        shares_a_tab(&app, &engine, nested, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the nested popup's bar");
        assert_eq!(capturer, tab);
        app.stop_sharing(&capturer, &shown);
        assert!(stopped(&engine, nested));
    }

    #[test]
    fn a_popup_windows_capture_shows_on_its_openers_tab_and_can_be_stopped() {
        use ardia_ui::host::UiHost as _;
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        engine.simulate_capture(popup, true, None).expect("capture");
        pump_share(&app);
        assert_eq!(
            app.tab_capture(&tab),
            Some(ardia_ui::host_data::CaptureBadge::Screen)
        );
        assert!(app.media_access(&tab).screen);
        assert!(!app.shared_tab(&other));

        shares_a_tab(&app, &engine, popup, &other);
        assert!(app.shared_tab(&other));
        assert_eq!(
            app.tab_capture(&other),
            Some(ardia_ui::host_data::CaptureBadge::Screen)
        );
        let (capturer, share) = app.share_bar_for(&other).expect("the share bar");
        assert_eq!(capturer, tab);
        assert_eq!(share.captured, other);

        app.stop_sharing(&capturer, &share);
        assert!(stopped(&engine, popup));
        assert!(!stopped(
            &engine,
            app.engine_tab(&tab).expect("the opener's page")
        ));

        engine
            .simulate_capture(popup, false, None)
            .expect("capture ends");
        pump_share(&app);
        assert!(app.tab_capture(&tab).is_none());
        assert!(!app.shared_tab(&other));
        assert!(
            !app.capture_possible
                .load(std::sync::atomic::Ordering::Acquire)
        );
    }

    #[test]
    fn share_bar_actions_act_on_the_share_the_bar_shows() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        let tab_page = app.engine_tab(&tab).expect("the opener's page");
        shares_a_tab(&app, &engine, tab_page, &other);
        let (_, own) = app.share_bar_for(&other).expect("the tab's own bar");
        app.dismiss_share_bar(&tab, &own, &other);

        shares_a_tab(&app, &engine, popup, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the popup's bar");
        assert_eq!(shown.origin, "https://huddle.example");

        app.stop_sharing(&capturer, &shown);
        assert!(stopped(&engine, popup));
        assert!(
            !stopped(&engine, tab_page),
            "the dismissed share keeps going"
        );

        app.dismiss_share_bar(&capturer, &shown, &other);
        assert!(app.share_bar_for(&other).is_none());
    }

    #[test]
    fn an_outgoing_share_bar_never_acts_on_another_capture() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        let tab_page = app.engine_tab(&tab).expect("the opener's page");
        shares_a_tab(&app, &engine, popup, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the popup's bar");

        engine
            .simulate_capture(popup, false, None)
            .expect("capture ends");
        engine
            .simulate_capture(tab_page, true, None)
            .expect("the opener shares a screen");
        pump_share(&app);
        app.stop_sharing(&capturer, &shown);
        assert!(!stopped(&engine, tab_page));
        assert!(!stopped(&engine, popup));
    }

    #[test]
    fn a_picker_click_answers_only_the_request_it_showed() {
        let (_scope, app, _engine, tab) = share_test_app();
        let ask = |id: &str| {
            app.bridge.lock().share.requests.insert(
                tab.clone(),
                DisplayRequest {
                    id: id.into(),
                    origin: "https://meet.example".into(),
                    frame_origin: "https://meet.example".into(),
                },
            );
        };
        ask("first");
        let shown = app.display_request_for(&tab).expect("the first picker").id;
        ask("second");

        app.answer_display_request(&tab, Some(&shown), Some("screen:1:0".into()));
        let newer = app.display_request_for(&tab).expect("the newer picker");
        assert_ne!(newer.id, shown);

        app.answer_display_request(&tab, Some(&shown), None);
        assert!(app.display_request_for(&tab).is_some());
        app.answer_display_request(&tab, Some(&newer.id), None);
        assert!(app.display_request_for(&tab).is_none());
    }

    #[test]
    fn an_ended_share_cleanup_leaves_a_newer_share_alone() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        let next = second_tab(&app, "https://notes.example/");
        let held = || {
            app.bridge
                .lock()
                .share
                .shares
                .get(&popup)
                .map(|share| share.id)
        };
        shares_a_tab(&app, &engine, popup, &other);
        let ended = held().expect("the first share");

        shares_a_tab(&app, &engine, popup, &next);
        let newest = held().expect("the newer share");
        assert_ne!(newest, ended);
        app.bridge.lock().share.capturing.remove(&popup);
        app.end_idle_share(popup, ended);
        assert_eq!(held(), Some(newest));

        app.end_idle_share(popup, newest);
        assert_eq!(held(), None);
    }

    #[test]
    fn share_bar_controls_act_on_the_popups_share_when_the_opener_shares_the_same_tab() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let other = second_tab(&app, "https://docs.example/");
        let third = second_tab(&app, "https://notes.example/");
        let tab_page = app.engine_tab(&tab).expect("the opener's page");
        shares_a_tab(&app, &engine, tab_page, &other);
        let (_, own) = app.share_bar_for(&other).expect("the opener's bar");
        app.dismiss_share_bar(&tab, &own, &other);

        shares_a_tab(&app, &engine, popup, &other);
        let (capturer, shown) = app.share_bar_for(&other).expect("the popup's bar");
        assert_eq!(capturer, tab);
        assert_eq!(shown.captured, own.captured);
        assert_ne!(shown.id, own.id);

        app.share_instead(&capturer, &shown, &third);
        pump_share(&app);
        let held = |page: EngineTabId| app.bridge.lock().share.shares[&page].clone();
        assert_eq!(held(tab_page).captured, other);
        let switched = held(popup);
        assert_eq!(switched.captured, third);

        app.dismiss_share_bar(&capturer, &switched, &third);
        assert!(held(popup).dismissed.contains(&third));
        assert!(!held(tab_page).dismissed.contains(&third));

        app.stop_sharing(&capturer, &switched);
        assert!(stopped(&engine, popup));
        assert!(!stopped(&engine, tab_page));
    }

    #[test]
    fn a_popup_share_skips_an_opener_moved_out_of_the_popups_window() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        if let Some(origin) = app.bridge.lock().share.popups.get_mut(&popup) {
            origin.home = ardia_engine::EngineWindowId::from_raw(999_999).expect("an id");
        }
        let other = second_tab(&app, "https://docs.example/");

        shares_a_tab(&app, &engine, popup, &other);
        assert!(app.share_bar_for(&other).is_none());
    }

    #[test]
    fn a_popup_share_shows_no_bar_when_its_fallback_tab_has_another_profile() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        let home = app
            .engine_window(&app.window_of(&tab).expect("the opener's window"))
            .expect("the opener's engine window");
        app.note_share_popup(popup, home, None);
        if let Some(origin) = app.bridge.lock().share.popups.get_mut(&popup) {
            origin.profile = ardia_engine::EngineProfileId::from_raw(999_999);
        }
        let other = second_tab(&app, "https://docs.example/");

        shares_a_tab(&app, &engine, popup, &other);
        assert!(app.share_bar_for(&other).is_none());
    }

    #[test]
    fn an_unlisted_page_that_is_no_known_popup_shows_no_bar() {
        let (_scope, app, engine, tab) = share_test_app();
        let popup = huddle_popup(&app, &engine, &tab);
        app.bridge.lock().share.popups.remove(&popup);
        let other = second_tab(&app, "https://docs.example/");

        shares_a_tab(&app, &engine, popup, &other);
        assert!(app.share_bar_for(&other).is_none());
        assert!(app.share_bar_for(&tab).is_none());
        assert!(!app.shared_tab(&other));
    }

    #[test]
    fn a_page_sharing_one_tab_offers_the_switch_and_makes_it() {
        let (_scope, app, engine, tab) = share_test_app();
        let first = second_tab(&app, "https://docs.example/");
        let third = second_tab(&app, "https://other.example/");
        let popup = huddle_popup(&app, &engine, &tab);
        shares_a_tab(&app, &engine, popup, &first);

        let (capturer, shown) = app.share_bar_for(&third).expect("the share bar");
        app.share_instead(&capturer, &shown, &third);
        pump_share(&app);
        assert!(switched(&engine));
        assert!(app.shared_tab(&third));
        assert!(!app.shared_tab(&first));
    }
}
