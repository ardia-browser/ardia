use std::cell::Cell;

use ardia_profile::expect::{self, Kind, Stage};
use gpui::{Context, Window};

use super::{BrowserWindowView, Outcome, PanelKey, PanelMsg};
use crate::window_health::{expect_in, window_number};

thread_local! {
    static REPLAYING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn submits(msg: &PanelMsg) -> bool {
    matches!(msg, PanelMsg::Go | PanelMsg::Key(PanelKey::Enter { .. }))
}

pub(super) fn replaying(replay: impl FnOnce()) {
    let was = REPLAYING.with(|replaying| replaying.replace(true));
    replay();
    REPLAYING.with(|replaying| replaying.set(was));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubmitEnd {
    Reached,
    Queued,
    Dropped,
    Untouched,
}

impl SubmitEnd {
    pub(super) fn of(submitted: bool, outcome: &Outcome, queued_keys: usize) -> Self {
        match outcome {
            Outcome::Go { .. } => SubmitEnd::Reached,
            _ if !submitted => SubmitEnd::Untouched,
            Outcome::Stay if queued_keys > 0 => SubmitEnd::Queued,
            _ => SubmitEnd::Dropped,
        }
    }
}

impl BrowserWindowView {
    pub(super) fn submit_began(
        &self,
        submitted: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if submitted && !REPLAYING.with(Cell::get) {
            expect_in(window.window_handle(), Kind::SubmitNavigate, cx);
        }
        submitted
    }

    pub(super) fn queue_panel_key(
        &mut self,
        msg: &PanelMsg,
        submitted: bool,
        window: &Window,
    ) -> bool {
        let PanelMsg::Key(key) = msg else {
            return false;
        };
        if !self.panel.queue_key(*key) {
            return false;
        }
        let end = SubmitEnd::of(submitted, &Outcome::Stay, self.panel.queued_keys());
        self.finish_submit(end, window);
        true
    }

    fn finish_submit(&self, end: SubmitEnd, window: &Window) {
        let number = window_number(window);
        match end {
            SubmitEnd::Reached => {
                expect::fulfil_window(Kind::SubmitNavigate, number);
            }
            SubmitEnd::Queued => {
                expect::advance_window(Kind::SubmitNavigate, number, Stage::Queued);
            }
            SubmitEnd::Dropped => {
                expect::cancel_window(Kind::SubmitNavigate, number);
            }
            SubmitEnd::Untouched => {}
        }
        let queued = u32::try_from(self.panel.queued_keys()).unwrap_or(u32::MAX);
        expect::update_health(number, |health| health.queued_keys = queued);
    }

    pub(super) fn run_submitted(
        &mut self,
        submitted: bool,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = SubmitEnd::of(submitted, &outcome, self.panel.queued_keys());
        if end != SubmitEnd::Reached {
            self.finish_submit(end, window);
        }
        self.run_outcome(outcome, window, cx);
        if end == SubmitEnd::Reached {
            self.finish_submit(end, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_submit_that_stays_with_keys_queued_keeps_waiting() {
        let go = Outcome::Go {
            url: String::new(),
            disposition: crate::omnibox::Disposition::Current,
        };
        assert_eq!(SubmitEnd::of(false, &go, 0), SubmitEnd::Reached);
        assert_eq!(SubmitEnd::of(true, &Outcome::Stay, 1), SubmitEnd::Queued);
        assert_eq!(SubmitEnd::of(true, &Outcome::Stay, 0), SubmitEnd::Dropped);
        assert_eq!(SubmitEnd::of(true, &Outcome::Close, 0), SubmitEnd::Dropped);
        assert_eq!(
            SubmitEnd::of(false, &Outcome::Stay, 3),
            SubmitEnd::Untouched
        );
        assert!(submits(&PanelMsg::Go));
        assert!(!submits(&PanelMsg::Key(PanelKey::Tab)));
    }
}
