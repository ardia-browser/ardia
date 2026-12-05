use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use ardia_state::TabId;
use ardia_ui::host_data::HostTopics;
use ardia_ui::window::page_overlays::HandoffCard;
use futures::channel::oneshot;

use crate::coordinator::AppCoordinator;

pub const DEFAULT_SECONDS: u64 = 300;
pub const MAX_SECONDS: u64 = 600;
pub const HANDOFF_WAIT: std::time::Duration = std::time::Duration::from_secs(MAX_SECONDS + 10);
pub const MAX_PENDING: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Cancelled,
    Timeout,
    Closed,
}

impl Outcome {
    pub const fn word(self) -> &'static str {
        match self {
            Outcome::Done => "done",
            Outcome::Cancelled => "cancelled",
            Outcome::Timeout => "timeout",
            Outcome::Closed => "closed",
        }
    }
}

pub struct Pending {
    pub id: String,
    pub connection: u64,
    pub card: HandoffCard,
    pub reply: oneshot::Sender<Outcome>,
}

#[derive(Default)]
pub struct HandoffBook {
    by_tab: HashMap<TabId, Pending>,
}

impl HandoffBook {
    pub fn card(&self, tab: &TabId) -> Option<HandoffCard> {
        self.by_tab.get(tab).map(|pending| pending.card.clone())
    }

    pub fn held(&self, tab: &TabId) -> bool {
        self.by_tab.contains_key(tab)
    }

    pub fn room_for(&self, tab: &TabId) -> Result<(), &'static str> {
        if self.by_tab.contains_key(tab) {
            return Err("That tab is already handed to the person.");
        }
        if self.by_tab.len() >= MAX_PENDING {
            return Err(
                "The person already has the most tabs Ardia hands over at once; wait for one to end.",
            );
        }
        Ok(())
    }

    pub fn begin(&mut self, tab: TabId, pending: Pending) -> Result<(), &'static str> {
        self.room_for(&tab)?;
        self.by_tab.insert(tab, pending);
        Ok(())
    }

    pub fn take(&mut self, tab: &TabId, id: &str) -> Option<Pending> {
        if self.by_tab.get(tab).is_none_or(|pending| pending.id != id) {
            return None;
        }
        self.by_tab.remove(tab)
    }

    pub fn entries(&self) -> Vec<(TabId, String)> {
        self.by_tab
            .iter()
            .map(|(tab, pending)| (tab.clone(), pending.id.clone()))
            .collect()
    }

    pub fn take_connection(&mut self, connection: u64) -> Vec<Pending> {
        let all = std::mem::take(&mut self.by_tab);
        let (ended, kept): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|(_, pending)| pending.connection == connection);
        self.by_tab = kept.into_iter().collect();
        ended.into_iter().map(|(_, pending)| pending).collect()
    }

    pub fn clear(&mut self) -> Vec<Pending> {
        std::mem::take(&mut self.by_tab).into_values().collect()
    }
}

pub(crate) fn site_of(url: &str) -> String {
    let host = ardia_state::omnibox::url::host_of(url);
    if host.is_empty() {
        "this page".to_owned()
    } else {
        host
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn next_id() -> String {
    format!("handoff-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

impl AppCoordinator {
    pub fn handoff_card(&self, tab: &TabId) -> Option<HandoffCard> {
        self.page_overlay_of(tab).handoff
    }

    pub fn handoff_held(&self, tab: &TabId) -> bool {
        self.bridge.lock().handoffs.held(tab)
    }

    pub(crate) fn handoff_room(&self, tab: &TabId) -> Result<(), &'static str> {
        self.bridge.lock().handoffs.room_for(tab)
    }

    pub(crate) fn begin_handoff(&self, tab: TabId, pending: Pending) -> Result<(), &'static str> {
        let id = pending.id.clone();
        self.bridge.lock().handoffs.begin(tab.clone(), pending)?;
        ardia_telemetry::counts::count("cli_handoffs");
        self.signal.emit(HostTopics::PAGE);
        if self.store().snapshot().tab(tab.as_str()).is_none() {
            self.end_handoff(&tab, &id, Outcome::Closed);
        }
        Ok(())
    }

    pub(crate) fn answer_handoff_now(&self, tab: &TabId, id: &str, done: bool) {
        self.end_handoff(
            tab,
            id,
            if done {
                Outcome::Done
            } else {
                Outcome::Cancelled
            },
        );
    }

    pub(crate) fn end_handoff(&self, tab: &TabId, id: &str, outcome: Outcome) {
        let taken = self.bridge.lock().handoffs.take(tab, id);
        if let Some(pending) = taken {
            self.finish_handoff(pending, outcome);
        }
    }

    pub(crate) fn end_closed_handoffs(&self) {
        let held = self.bridge.lock().handoffs.entries();
        if held.is_empty() {
            return;
        }
        let state = self.store().snapshot();
        for (tab, id) in held {
            if state.tab(tab.as_str()).is_none() {
                self.end_handoff(&tab, &id, Outcome::Closed);
            }
        }
    }

    pub(crate) fn end_handoffs_for(&self, connection: u64) {
        let taken = self.bridge.lock().handoffs.take_connection(connection);
        for pending in taken {
            self.finish_handoff(pending, Outcome::Closed);
        }
    }

    pub(crate) fn end_all_handoffs(&self) {
        let taken = self.bridge.lock().handoffs.clear();
        for pending in taken {
            self.finish_handoff(pending, Outcome::Closed);
        }
    }

    fn finish_handoff(&self, pending: Pending, outcome: Outcome) {
        ardia_telemetry::counts::count(match outcome {
            Outcome::Done => "cli_handoff_done",
            Outcome::Cancelled => "cli_handoff_cancelled",
            Outcome::Timeout => "cli_handoff_timeout",
            Outcome::Closed => "cli_handoff_closed",
        });
        self.signal.emit(HostTopics::PAGE);
        let _ = pending.reply.send(outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: &str, connection: u64) -> Pending {
        let (reply, _answer) = oneshot::channel();
        Pending {
            id: id.into(),
            connection,
            card: HandoffCard {
                id: id.into(),
                site: "bank.example".into(),
                reason: "Solve the CAPTCHA".into(),
                hint: None,
            },
            reply,
        }
    }

    #[test]
    fn one_tab_holds_one_handoff_and_an_answer_must_name_it() {
        let mut book = HandoffBook::default();
        let tab = TabId::new("t1");
        assert!(book.begin(tab.clone(), pending("a", 1)).is_ok());
        assert!(book.begin(tab.clone(), pending("b", 1)).is_err());
        assert!(book.take(&tab, "b").is_none(), "another id doesn't take it");
        assert_eq!(book.card(&tab).map(|card| card.id), Some("a".into()));
        assert!(book.take(&tab, "a").is_some());
        assert!(!book.held(&tab));
    }

    #[test]
    fn a_connection_ends_only_its_own_handoffs() {
        let mut book = HandoffBook::default();
        book.begin(TabId::new("a"), pending("a", 1)).unwrap();
        book.begin(TabId::new("b"), pending("b", 2)).unwrap();
        let ended = book.take_connection(1);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].card.id, "a");
        assert!(book.held(&TabId::new("b")));
    }

    #[test]
    fn four_tabs_at_once_is_the_most() {
        let mut book = HandoffBook::default();
        for n in 0..MAX_PENDING {
            book.begin(TabId::new(format!("t{n}")), pending("a", 1))
                .unwrap();
        }
        assert!(
            book.begin(TabId::new("one-more"), pending("a", 1)).is_err(),
            "a fifth tab waits"
        );
    }

    #[test]
    fn a_tab_that_closed_before_its_handoff_began_answers_closed_at_once() {
        let store = std::sync::Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("handoff-gone"),
        ));
        let engine: std::sync::Arc<dyn ardia_engine::BrowserEngine> =
            std::sync::Arc::new(ardia_engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, crate::CoordinatorConfig::default());
        app.start();
        app.pump();
        let gone = TabId::new("closed-before-the-handoff");
        let (reply, mut answer) = oneshot::channel();
        app.begin_handoff(
            gone.clone(),
            Pending {
                id: "late".into(),
                connection: 1,
                card: HandoffCard::default(),
                reply,
            },
        )
        .expect("the book had room");
        assert_eq!(answer.try_recv(), Ok(Some(Outcome::Closed)));
        assert!(!app.handoff_held(&gone), "no card is left behind");
    }

    #[test]
    fn an_update_from_before_a_tab_existed_never_ends_its_handoff() {
        let store = std::sync::Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("handoff-stale"),
        ));
        let engine: std::sync::Arc<dyn ardia_engine::BrowserEngine> =
            std::sync::Arc::new(ardia_engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, crate::CoordinatorConfig::default());
        app.start();
        app.pump();
        let before_the_tab = app.store().snapshot();
        let window = app.focused_window().expect("a window");
        let tab = app
            .dispatch_action(ardia_state::Action::NewTab {
                window,
                tab: ardia_state::NewTab {
                    url: Some("https://bank.example/".into()),
                    ..ardia_state::NewTab::default()
                },
            })
            .expect("a tab opens")
            .tab
            .expect("its id");
        let (reply, mut answer) = oneshot::channel();
        app.begin_handoff(
            tab.clone(),
            Pending {
                id: "fresh".into(),
                connection: 1,
                card: HandoffCard::default(),
                reply,
            },
        )
        .expect("the tab is handed over");
        app.note_store_update(&ardia_state::Update {
            revision: 0,
            changes: std::sync::Arc::new(ardia_state::ChangeSet {
                topics: ardia_state::Topics::TABS,
                tabs: Vec::new(),
                windows: Vec::new(),
                profiles: Vec::new(),
                groups: Vec::new(),
                closed_cast_dialogs: Vec::new(),
                splits: Vec::new(),
                cosmetic_only: false,
                in_memory: false,
                page_details_only: false,
                progress_only: false,
            }),
            state: before_the_tab,
            stamp: None,
        });
        assert!(app.handoff_held(&tab), "a late update leaves the card");
        assert_eq!(answer.try_recv(), Ok(None), "and the caller keeps waiting");
    }

    #[cfg(target_os = "macos")]
    mod pressed {
        use std::sync::Arc;

        use ardia_state::actions::Action;
        use ardia_ui::{OpenWindowTarget, UiHost};
        use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};

        use super::*;

        fn settle(app: &AppCoordinator, cx: &mut TestAppContext) {
            for _ in 0..3 {
                app.pump();
                cx.run_until_parked();
            }
        }

        fn opened(cx: &mut TestAppContext) -> (Arc<AppCoordinator>, TabId, AnyWindowHandle) {
            cx.update(ardia_ui::bind_global_keybindings);
            let store = Arc::new(ardia_state::BrowserStore::in_memory(
                ardia_state::BrowserState::from_session(
                    ardia_state::persistence::session::SessionData::fresh(Default::default()),
                    1_795_000_000_000,
                ),
                ardia_state::ids::IdGen::with_launch("handoff-card"),
            ));
            let engine: Arc<dyn ardia_engine::BrowserEngine> =
                Arc::new(ardia_engine::MockBrowserEngine::started());
            let app = AppCoordinator::new(
                store,
                engine,
                crate::CoordinatorConfig {
                    background: true,
                    scratch: true,
                    ..crate::CoordinatorConfig::default()
                },
            );
            app.start();
            app.pump();
            let window = app.focused_window().expect("a window");
            let tab = app
                .dispatch_action(Action::NewTab {
                    window: window.clone(),
                    tab: ardia_state::NewTab {
                        url: Some("https://bank.example/login".into()),
                        ..ardia_state::NewTab::default()
                    },
                })
                .expect("a page")
                .tab
                .expect("a tab");
            let host: Arc<dyn UiHost> = app.clone();
            let handle = cx
                .update(|cx| {
                    ardia_ui::open_browser_window(
                        host,
                        OpenWindowTarget {
                            window_id: window,
                            ..OpenWindowTarget::default()
                        },
                        cx,
                    )
                })
                .expect("the window opens");
            settle(&app, cx);
            (app, tab, handle)
        }

        fn press(
            app: &AppCoordinator,
            cx: &mut TestAppContext,
            handle: AnyWindowHandle,
            selector: &'static str,
        ) {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(200));
            settle(app, cx);
            let mut visual = VisualTestContext::from_window(handle, cx);
            visual.run_until_parked();
            let bounds = visual
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is on screen"));
            visual.simulate_click(bounds.center(), gpui::Modifiers::none());
            visual.run_until_parked();
            settle(app, cx);
        }

        fn handed(app: &AppCoordinator, tab: &TabId) -> oneshot::Receiver<Outcome> {
            let (reply, answer) = oneshot::channel();
            let id = next_id();
            app.begin_handoff(
                tab.clone(),
                Pending {
                    id: id.clone(),
                    connection: 1,
                    card: HandoffCard {
                        id,
                        site: site_of("https://bank.example/login"),
                        reason: "Solve the CAPTCHA".into(),
                        hint: None,
                    },
                    reply,
                },
            )
            .expect("the tab is handed over");
            answer
        }

        #[gpui::test]
        fn pressing_done_on_the_card_answers_through_the_app(cx: &mut TestAppContext) {
            let (app, tab, handle) = opened(cx);
            let mut answer = handed(&app, &tab);
            settle(&app, cx);
            press(&app, cx, handle, "handoff-done");
            assert_eq!(answer.try_recv(), Ok(Some(Outcome::Done)));
            assert!(!app.handoff_held(&tab), "the card goes with the answer");
        }

        #[gpui::test]
        fn pressing_cancel_on_the_card_answers_through_the_app(cx: &mut TestAppContext) {
            let (app, tab, handle) = opened(cx);
            let mut answer = handed(&app, &tab);
            settle(&app, cx);
            press(&app, cx, handle, "handoff-cancel");
            assert_eq!(answer.try_recv(), Ok(Some(Outcome::Cancelled)));
            assert!(!app.handoff_held(&tab));
        }
    }
}
