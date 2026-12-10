use std::time::{Duration, Instant};

use ardia_engine::EngineTabId;
use ardia_state::splits::SplitSide;
use ardia_state::{Action, TabId, WindowId};
use serde_json::{Value, json};

use crate::coordinator::AppCoordinator;
use crate::link_clicks::NoteFrom;

pub const PAGE_OPENS_WITHIN: Duration = Duration::from_millis(1500);
pub const LATE_TABS_WITHIN: Duration = Duration::from_secs(5);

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabOrigin {
    PeekHandoff,
    OtherClick,
    Unknown,
}

impl TabOrigin {
    pub fn of(waits_for_click: bool, noted_by: Option<NoteFrom>) -> Self {
        match (waits_for_click, noted_by) {
            (false, _) => TabOrigin::OtherClick,
            (true, Some(NoteFrom::PeekHandoff)) => TabOrigin::PeekHandoff,
            (true, Some(NoteFrom::Click)) => TabOrigin::OtherClick,
            (true, None) => TabOrigin::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandoffArrival {
    Peek(Option<[f32; 2]>),
    Split,
    LateDuplicate,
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

    pub fn waiting(&self) -> bool {
        !self.opened_here
    }

    pub fn arrival(
        &self,
        window: &WindowId,
        url: &str,
        origin: TabOrigin,
    ) -> Option<HandoffArrival> {
        if self.window != *window || self.url != url {
            return None;
        }
        match (self.opened_here, origin) {
            (false, TabOrigin::OtherClick) => None,
            (false, _) => Some(match self.kind {
                HandoffKind::Peek => HandoffArrival::Peek(self.click_px),
                HandoffKind::Split => HandoffArrival::Split,
            }),
            (true, TabOrigin::PeekHandoff) => Some(HandoffArrival::LateDuplicate),
            (true, _) => None,
        }
    }

    pub fn refused_by(&self, refusal: Option<&Value>) -> bool {
        refusal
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
        source: TabId,
        handoff: PeekHandoff,
    ) {
        let request = json!({ "url": handoff.url }).to_string();
        let asked_at = handoff.at;
        {
            let mut bridge = self.bridge.lock();
            bridge.peek_handoffs.retain(|_, earlier| {
                earlier.waiting()
                    || asked_at.saturating_duration_since(earlier.at) < LATE_TABS_WITHIN
            });
            bridge.peek_handoffs.insert(source.clone(), handoff);
        }
        let asked = self
            .engine()
            .map(|engine| engine.call_page(engine_tab, "peekOpen", &request));
        match asked {
            Some(Ok(())) => {
                let waiting = source.clone();
                if !self.later_under(
                    "ardia-peek-handoff",
                    crate::counted::token(),
                    PAGE_OPENS_WITHIN,
                    move |me| {
                        me.open_handed_peek_here(&waiting, asked_at);
                    },
                ) {
                    self.open_handed_peek_here(&source, asked_at);
                }
            }
            Some(Err(problem)) => {
                log::debug!("the page couldn't open its peek: {problem}");
                self.open_handed_peek_here(&source, asked_at);
            }
            None => {
                self.open_handed_peek_here(&source, asked_at);
            }
        }
    }

    pub(crate) fn page_refused_peek_open(
        &self,
        engine_tab: EngineTabId,
        message: &ardia_engine::PageMessage,
    ) {
        if !message.main_frame {
            return;
        }
        let Some(source) = self.state_tab(engine_tab) else {
            return;
        };
        let refusal = message.data();
        let waiting = self
            .bridge
            .lock()
            .peek_handoffs
            .get(&source)
            .filter(|handoff| handoff.waiting() && handoff.refused_by(refusal.as_ref()))
            .map(|handoff| handoff.at);
        if let Some(asked_at) = waiting
            && self.open_handed_peek_here(&source, asked_at)
        {
            ardia_telemetry::counts::count("peek_handoffs_refused_by_page");
        }
    }

    fn open_handed_peek_here(&self, source: &TabId, asked_at: Instant) -> bool {
        let action = {
            let mut bridge = self.bridge.lock();
            let Some(handoff) = bridge
                .peek_handoffs
                .get_mut(source)
                .filter(|handoff| handoff.waiting() && handoff.at == asked_at)
            else {
                return false;
            };
            handoff.opened_here = true;
            handoff.open_action(source.clone())
        };
        match self.dispatch_action(action) {
            Ok(_) => {
                ardia_telemetry::counts::count("peek_handoffs_opened_here");
                true
            }
            Err(problem) => {
                log::debug!("a peek didn't open: {problem}");
                self.bridge.lock().peek_handoffs.remove(source);
                false
            }
        }
    }

    pub(crate) fn take_peek_handoff(
        &self,
        source: &TabId,
        window: &WindowId,
        url: &str,
        origin: TabOrigin,
    ) -> Option<HandoffArrival> {
        let mut bridge = self.bridge.lock();
        let arrival = bridge
            .peek_handoffs
            .get(source)?
            .arrival(window, url, origin);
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

    const ORIGINS: [TabOrigin; 3] = [
        TabOrigin::PeekHandoff,
        TabOrigin::OtherClick,
        TabOrigin::Unknown,
    ];

    fn arrives(handoff: &PeekHandoff, origin: TabOrigin) -> Option<HandoffArrival> {
        handoff.arrival(&WindowId::new("w-1"), "https://example.com/a", origin)
    }

    #[test]
    fn the_tab_the_page_opened_becomes_the_peek_with_its_click_point() {
        let waiting = handoff(Instant::now());
        for origin in [TabOrigin::PeekHandoff, TabOrigin::Unknown] {
            assert_eq!(
                arrives(&waiting, origin),
                Some(HandoffArrival::Peek(Some([10.0, 20.0]))),
                "{origin:?}"
            );
        }
    }

    #[test]
    fn a_tab_from_another_click_never_takes_the_handed_peek() {
        let waiting = handoff(Instant::now());
        assert_eq!(arrives(&waiting, TabOrigin::OtherClick), None);
        let mut opened_here = handoff(Instant::now());
        opened_here.opened_here = true;
        assert_eq!(arrives(&opened_here, TabOrigin::OtherClick), None);
        assert_eq!(arrives(&opened_here, TabOrigin::Unknown), None);
    }

    #[test]
    fn only_the_page_tab_noted_for_the_handoff_is_a_late_duplicate_once_ardia_opened_the_peek() {
        let mut opened_here = handoff(Instant::now());
        opened_here.opened_here = true;
        assert_eq!(
            arrives(&opened_here, TabOrigin::PeekHandoff),
            Some(HandoffArrival::LateDuplicate)
        );
    }

    #[test]
    fn another_url_or_window_is_not_the_handed_peek() {
        for opened_here in [false, true] {
            let mut handed = handoff(Instant::now());
            handed.opened_here = opened_here;
            for origin in ORIGINS {
                assert_eq!(
                    handed.arrival(&WindowId::new("w-1"), "https://example.com/b", origin),
                    None
                );
                assert_eq!(
                    handed.arrival(&WindowId::new("w-2"), "https://example.com/a", origin),
                    None
                );
            }
        }
    }

    #[test]
    fn a_tab_is_from_the_handoff_only_when_it_waited_for_a_click_and_matched_the_handoff_note() {
        assert_eq!(
            TabOrigin::of(true, Some(NoteFrom::PeekHandoff)),
            TabOrigin::PeekHandoff
        );
        assert_eq!(
            TabOrigin::of(true, Some(NoteFrom::Click)),
            TabOrigin::OtherClick
        );
        assert_eq!(TabOrigin::of(true, None), TabOrigin::Unknown);
        for noted in [None, Some(NoteFrom::Click), Some(NoteFrom::PeekHandoff)] {
            assert_eq!(TabOrigin::of(false, noted), TabOrigin::OtherClick);
        }
    }

    #[test]
    fn only_a_refusal_naming_the_handed_url_counts() {
        let waiting = handoff(Instant::now());
        assert!(waiting.refused_by(Some(&json!({ "url": "https://example.com/a" }))));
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
        let split = PeekHandoff::split(
            WindowId::new("w-1"),
            "https://example.com/a".to_owned(),
            Instant::now(),
        );
        for origin in [TabOrigin::PeekHandoff, TabOrigin::Unknown] {
            assert_eq!(
                split.arrival(&WindowId::new("w-1"), "https://example.com/a", origin),
                Some(HandoffArrival::Split),
                "{origin:?}"
            );
        }
        assert_eq!(
            split.arrival(
                &WindowId::new("w-1"),
                "https://example.com/a",
                TabOrigin::OtherClick
            ),
            None
        );
        assert_eq!(
            split.arrival(
                &WindowId::new("w-1"),
                "https://example.com/b",
                TabOrigin::PeekHandoff
            ),
            None
        );
        let mut opened_here = split;
        opened_here.opened_here = true;
        assert_eq!(
            opened_here.arrival(
                &WindowId::new("w-1"),
                "https://example.com/a",
                TabOrigin::PeekHandoff
            ),
            Some(HandoffArrival::LateDuplicate)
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
        let source = TabId::new("tab-a");
        match handoff(Instant::now()).open_action(source.clone()) {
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
