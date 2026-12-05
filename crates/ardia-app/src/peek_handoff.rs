use std::time::{Duration, Instant};

use ardia_engine::{EngineTabId, PageMessage};
use ardia_state::splits::SplitSide;
use ardia_state::{Action, TabId, WindowId};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;

pub const PAGE_OPENS_WITHIN: Duration = Duration::from_millis(1500);
pub const LATE_TAB_WITHIN: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffKind {
    Peek,
    Split,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeekHandoff {
    pub kind: HandoffKind,
    pub window: WindowId,
    pub url: String,
    pub click_px: Option<[f32; 2]>,
    pub at: Instant,
    pub opened_here: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandoffArrival {
    Peek(Option<[f32; 2]>),
    Split,
    AlreadyOpen,
}

impl PeekHandoff {
    pub fn new(window: WindowId, url: String, click_px: Option<[f32; 2]>, at: Instant) -> Self {
        Self {
            kind: HandoffKind::Peek,
            window,
            url,
            click_px,
            at,
            opened_here: false,
        }
    }

    pub fn split(window: WindowId, url: String, at: Instant) -> Self {
        Self {
            kind: HandoffKind::Split,
            ..Self::new(window, url, None, at)
        }
    }

    pub fn arrival(&self, window: &WindowId, url: &str, now: Instant) -> Option<HandoffArrival> {
        if self.window != *window || self.url != url {
            return None;
        }
        let age = now.saturating_duration_since(self.at);
        if self.opened_here {
            (age <= LATE_TAB_WITHIN).then_some(HandoffArrival::AlreadyOpen)
        } else {
            (age <= PAGE_OPENS_WITHIN).then_some(match self.kind {
                HandoffKind::Peek => HandoffArrival::Peek(self.click_px),
                HandoffKind::Split => HandoffArrival::Split,
            })
        }
    }

    pub fn refused_by(&self, refusal: Option<&Value>) -> bool {
        !self.opened_here
            && refusal
                .and_then(Value::as_object)
                .and_then(|refusal| refusal.get("url"))
                .and_then(Value::as_str)
                .is_some_and(|url| url == self.url)
    }

    pub fn open_action(&self, source: TabId) -> Action {
        match self.kind {
            HandoffKind::Peek => open_peek_action(&self.window, &self.url, &source, self.click_px),
            HandoffKind::Split => Action::OpenSplitPane {
                window: self.window.clone(),
                side: SplitSide::Right,
                url: Some(self.url.clone()),
            },
        }
    }
}

pub fn open_peek_action(
    window: &WindowId,
    url: &str,
    source: &TabId,
    click_px: Option<[f32; 2]>,
) -> Action {
    match click_px {
        Some(click_px) => Action::OpenPeekAt {
            window: window.clone(),
            url: url.to_owned(),
            source: Some(source.clone()),
            click_px,
        },
        None => Action::OpenPeek {
            window: window.clone(),
            url: url.to_owned(),
            source: Some(source.clone()),
        },
    }
}

impl AppCoordinator {
    pub(crate) fn hand_peek_to_page(
        &self,
        engine_tab: EngineTabId,
        message: &PageMessage,
        source: TabId,
        handoff: PeekHandoff,
    ) {
        let request = json!({ "url": handoff.url }).to_string();
        let asked_at = handoff.at;
        self.bridge
            .lock()
            .peek_handoffs
            .insert(source.clone(), handoff);
        let asked = self.engine().map(|engine| {
            if message.main_frame {
                engine.call_page(engine_tab, "peekOpen", &request)
            } else {
                engine.call_frame(engine_tab, &message.frame_id, "peekOpen", &request)
            }
        });
        match asked {
            Some(Ok(())) => {
                let waiting = source.clone();
                if !self.later_under(
                    "ardia-peek-handoff",
                    crate::counted::token(),
                    PAGE_OPENS_WITHIN,
                    move |me| me.open_handed_peek_here(&waiting, asked_at),
                ) {
                    self.open_handed_peek_here(&source, asked_at);
                }
            }
            Some(Err(problem)) => {
                log::debug!("the page couldn't open its peek: {problem}");
                self.open_handed_peek_here(&source, asked_at);
            }
            None => self.open_handed_peek_here(&source, asked_at),
        }
    }

    pub(crate) fn page_refused_peek_open(&self, engine_tab: EngineTabId, message: &PageMessage) {
        let Some(source) = self.state_tab(engine_tab) else {
            return;
        };
        let refusal = message.data();
        let waiting = self
            .bridge
            .lock()
            .peek_handoffs
            .get(&source)
            .filter(|handoff| handoff.refused_by(refusal.as_ref()))
            .map(|handoff| handoff.at);
        if let Some(asked_at) = waiting {
            ardia_telemetry::counts::count("peek_handoffs_refused_by_page");
            self.open_handed_peek_here(&source, asked_at);
        }
    }

    fn open_handed_peek_here(&self, source: &TabId, asked_at: Instant) {
        let action = {
            let mut bridge = self.bridge.lock();
            let Some(handoff) = bridge
                .peek_handoffs
                .get_mut(source)
                .filter(|handoff| !handoff.opened_here && handoff.at == asked_at)
            else {
                return;
            };
            handoff.opened_here = true;
            handoff.at = Instant::now();
            handoff.open_action(source.clone())
        };
        ardia_telemetry::counts::count("peek_handoffs_opened_here");
        if let Err(problem) = self.dispatch_action(action) {
            log::debug!("a peek didn't open: {problem}");
        }
    }

    pub(crate) fn take_peek_handoff(
        &self,
        source: &TabId,
        window: &WindowId,
        url: &str,
    ) -> Option<HandoffArrival> {
        let now = Instant::now();
        let mut bridge = self.bridge.lock();
        bridge
            .peek_handoffs
            .retain(|_, handoff| now.saturating_duration_since(handoff.at) <= LATE_TAB_WITHIN);
        let arrival = bridge.peek_handoffs.get(source)?.arrival(window, url, now);
        if arrival.is_some() {
            bridge.peek_handoffs.remove(source);
        }
        arrival
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handoff(at: Instant) -> PeekHandoff {
        PeekHandoff::new(
            WindowId::new("w-1"),
            "https://example.com/a".to_owned(),
            Some([10.0, 20.0]),
            at,
        )
    }

    #[test]
    fn the_tab_the_page_opened_becomes_the_peek_with_its_click_point() {
        let at = Instant::now();
        assert_eq!(
            handoff(at).arrival(&WindowId::new("w-1"), "https://example.com/a", at),
            Some(HandoffArrival::Peek(Some([10.0, 20.0])))
        );
    }

    #[test]
    fn another_url_or_window_is_not_the_handed_peek() {
        let at = Instant::now();
        assert_eq!(
            handoff(at).arrival(&WindowId::new("w-1"), "https://example.com/b", at),
            None
        );
        assert_eq!(
            handoff(at).arrival(&WindowId::new("w-2"), "https://example.com/a", at),
            None
        );
    }

    #[test]
    fn a_tab_after_the_wait_is_not_taken_as_the_peek() {
        let at = Instant::now();
        let later = at + PAGE_OPENS_WITHIN + Duration::from_millis(1);
        assert_eq!(
            handoff(at).arrival(&WindowId::new("w-1"), "https://example.com/a", later),
            None
        );
    }

    #[test]
    fn a_late_tab_after_the_peek_opened_here_is_a_duplicate() {
        let at = Instant::now();
        let mut opened = handoff(at);
        opened.opened_here = true;
        let later = at + PAGE_OPENS_WITHIN * 2;
        assert_eq!(
            opened.arrival(&WindowId::new("w-1"), "https://example.com/a", later),
            Some(HandoffArrival::AlreadyOpen)
        );
        assert_eq!(
            opened.arrival(
                &WindowId::new("w-1"),
                "https://example.com/a",
                at + LATE_TAB_WITHIN + Duration::from_millis(1)
            ),
            None
        );
    }

    #[test]
    fn only_a_refusal_naming_the_handed_url_counts_and_only_before_it_opened() {
        let at = Instant::now();
        let waiting = handoff(at);
        assert!(waiting.refused_by(Some(&json!({ "url": "https://example.com/a" }))));
        let mut opened = handoff(at);
        opened.opened_here = true;
        assert!(!opened.refused_by(Some(&json!({ "url": "https://example.com/a" }))));
        assert!(!waiting.refused_by(None));
        for value in crate::control_ops::tests::shared_hostile_values() {
            assert!(!waiting.refused_by(Some(&value)), "{value}");
            assert!(
                !waiting.refused_by(Some(&json!({ "url": value }))),
                "{value}"
            );
            assert!(
                !waiting.refused_by(Some(&json!([{ "url": "https://example.com/a" }, value]))),
                "{value}"
            );
        }
        for near in [
            "https://example.com/a/",
            "https://example.com/A",
            "https://example.com/a ",
            " https://example.com/a",
            "https://example.com/a#",
            "https://example.com/a\u{0}",
        ] {
            assert!(!waiting.refused_by(Some(&json!({ "url": near }))), "{near}");
        }
    }

    #[test]
    fn the_tab_the_page_opened_for_a_split_link_joins_a_split() {
        let at = Instant::now();
        let split =
            PeekHandoff::split(WindowId::new("w-1"), "https://example.com/a".to_owned(), at);
        assert_eq!(
            split.arrival(&WindowId::new("w-1"), "https://example.com/a", at),
            Some(HandoffArrival::Split)
        );
        assert_eq!(
            split.arrival(&WindowId::new("w-1"), "https://example.com/b", at),
            None
        );
    }

    #[test]
    fn a_split_link_the_page_couldnt_open_opens_a_split_pane_here() {
        let split = PeekHandoff::split(
            WindowId::new("w-1"),
            "https://example.com/a".to_owned(),
            Instant::now(),
        );
        match split.open_action(TabId::new("tab-a")) {
            Action::OpenSplitPane { window, side, url } => {
                assert_eq!(window, WindowId::new("w-1"));
                assert_eq!(side, SplitSide::Right);
                assert_eq!(url.as_deref(), Some("https://example.com/a"));
            }
            other => panic!("expected OpenSplitPane, got {other:?}"),
        }
    }

    #[test]
    fn opening_here_keeps_the_click_point() {
        let at = Instant::now();
        let source = TabId::new("tab-a");
        match handoff(at).open_action(source.clone()) {
            Action::OpenPeekAt {
                url,
                source: from,
                click_px,
                ..
            } => {
                assert_eq!(url, "https://example.com/a");
                assert_eq!(from, Some(source));
                assert_eq!(click_px, [10.0, 20.0]);
            }
            other => panic!("expected OpenPeekAt, got {other:?}"),
        }
    }
}
