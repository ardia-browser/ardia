use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_state::{BrowserState, TabId, WindowId};

#[allow(dead_code)]
pub(crate) const AUTO_PIP_FULL_SCREEN_TAIL: Duration = Duration::from_secs(2);
pub(crate) const AUTO_PIP_FULL_SCREEN_ENTRY: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone, PartialEq, Eq)]
struct WindowPipHold {
    tab: TabId,
    until: Instant,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FullScreenPipHold {
    full_screen_tabs: HashMap<WindowId, TabId>,
    last_full_screen_tabs: HashMap<WindowId, TabId>,
    holds: HashMap<WindowId, WindowPipHold>,
    recheck_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PipHoldStep {
    pub(crate) held: bool,
    pub(super) began: bool,
    pub(super) recheck_after: Option<Duration>,
}

impl FullScreenPipHold {
    pub(super) fn recheck_not_scheduled(&mut self) {
        self.recheck_at = None;
    }

    #[allow(dead_code)]
    pub(crate) fn hold_for_window_exit(
        &mut self,
        window: &WindowId,
        still_shown: impl Fn(&WindowId, &TabId) -> bool,
        now: Instant,
        duration: Duration,
    ) {
        let Some(tab) = self
            .full_screen_tabs
            .get(window)
            .or_else(|| self.last_full_screen_tabs.get(window))
            .cloned()
        else {
            return;
        };
        if !still_shown(window, &tab) {
            return;
        }
        let until = now + duration;
        self.holds
            .entry(window.clone())
            .and_modify(|hold| {
                hold.tab = tab.clone();
                hold.until = hold.until.max(until);
            })
            .or_insert(WindowPipHold { tab, until });
        self.recheck_at = None;
    }

    pub(crate) fn note(
        &mut self,
        full_screen: Vec<(WindowId, TabId)>,
        still_shown: impl Fn(&WindowId, &TabId) -> bool,
        now: Instant,
    ) -> PipHoldStep {
        let next: HashMap<WindowId, TabId> = full_screen.into_iter().collect();
        let mut entered = false;
        let mut hold_updated = false;
        for (window, tab) in &next {
            self.last_full_screen_tabs
                .insert(window.clone(), tab.clone());
            if self.full_screen_tabs.get(window) != Some(tab) {
                entered = true;
                hold_updated = true;
                let until = now + AUTO_PIP_FULL_SCREEN_ENTRY;
                self.holds
                    .entry(window.clone())
                    .and_modify(|hold| {
                        hold.tab = tab.clone();
                        hold.until = hold.until.max(until);
                    })
                    .or_insert_with(|| WindowPipHold {
                        tab: tab.clone(),
                        until,
                    });
            }
        }
        for (window, old_tab) in &self.full_screen_tabs {
            if !next.contains_key(window) {
                if still_shown(window, old_tab) {
                    hold_updated = true;
                    let until = now + AUTO_PIP_FULL_SCREEN_TAIL;
                    self.holds
                        .entry(window.clone())
                        .and_modify(|hold| {
                            hold.tab = old_tab.clone();
                            hold.until = hold.until.max(until);
                        })
                        .or_insert_with(|| WindowPipHold {
                            tab: old_tab.clone(),
                            until,
                        });
                } else {
                    self.holds.remove(window);
                }
            }
        }
        self.full_screen_tabs = next;
        self.holds.retain(|window, hold| {
            hold.until > now
                && (self.full_screen_tabs.get(window) == Some(&hold.tab)
                    || still_shown(window, &hold.tab))
        });
        if hold_updated {
            self.recheck_at = None;
        }
        match self.moving_until(now) {
            Some((until, rest)) => {
                let ask = self.recheck_at != Some(until);
                self.recheck_at = Some(until);
                PipHoldStep {
                    held: true,
                    began: entered,
                    recheck_after: ask.then_some(rest),
                }
            }
            None => {
                self.recheck_at = None;
                PipHoldStep {
                    held: false,
                    began: entered,
                    recheck_after: None,
                }
            }
        }
    }

    fn moving_until(&self, now: Instant) -> Option<(Instant, Duration)> {
        self.holds
            .values()
            .map(|hold| hold.until)
            .filter_map(|until| {
                let rest = until
                    .checked_duration_since(now)
                    .filter(|rest| !rest.is_zero())?;
                Some((until, rest))
            })
            .max_by_key(|(until, _)| *until)
    }
}

pub(crate) fn tab_is_shown_in_window(state: &BrowserState, window: &WindowId, tab: &TabId) -> bool {
    state
        .shown_peek(window.as_str())
        .is_some_and(|peek| peek.tab_id == *tab)
        || state
            .window(window.as_str())
            .is_some_and(|browser| crate::reconcile::shown_tabs(state, browser).contains(tab))
}

#[cfg(test)]
mod tests {
    use super::{AUTO_PIP_FULL_SCREEN_ENTRY, AUTO_PIP_FULL_SCREEN_TAIL, FullScreenPipHold};
    use ardia_state::{TabId, WindowId};
    use std::time::{Duration, Instant};

    fn entries(pairs: &[(&str, &str)]) -> Vec<(WindowId, TabId)> {
        pairs
            .iter()
            .map(|(window, tab)| (WindowId::new(*window), TabId::new(*tab)))
            .collect()
    }

    fn always_shown(_: &WindowId, _: &TabId) -> bool {
        true
    }

    #[test]
    fn auto_pip_is_held_while_the_window_moves_in_and_out_of_full_screen_only() {
        let start = Instant::now();
        let mut hold = FullScreenPipHold::default();
        let idle = hold.note(entries(&[]), always_shown, start);
        assert!(!idle.held && !idle.began && idle.recheck_after.is_none());
        let entering = hold.note(entries(&[("a", "ta")]), always_shown, start);
        assert!(entering.held && entering.began);
        assert_eq!(entering.recheck_after, Some(AUTO_PIP_FULL_SCREEN_ENTRY));
        let moving = hold.note(
            entries(&[("a", "ta")]),
            always_shown,
            start + AUTO_PIP_FULL_SCREEN_ENTRY / 2,
        );
        assert!(moving.held && !moving.began);
        assert_eq!(moving.recheck_after, None, "one recheck per move");
        let settled = hold.note(
            entries(&[("a", "ta")]),
            always_shown,
            start + AUTO_PIP_FULL_SCREEN_ENTRY,
        );
        assert!(
            !settled.held,
            "a settled full-screen page may pop out when the user leaves for another app"
        );
        let left = start + Duration::from_secs(30);
        let leaving = hold.note(entries(&[]), always_shown, left);
        assert!(
            leaving.held,
            "the window's way out of full screen is held too"
        );
        assert_eq!(leaving.recheck_after, Some(AUTO_PIP_FULL_SCREEN_TAIL));
        let later = hold.note(
            entries(&[]),
            always_shown,
            left + AUTO_PIP_FULL_SCREEN_TAIL / 2,
        );
        assert!(later.held);
        assert_eq!(later.recheck_after, None, "one recheck per way out");
        hold.recheck_not_scheduled();
        assert!(
            hold.note(
                entries(&[]),
                always_shown,
                left + AUTO_PIP_FULL_SCREEN_TAIL * 3 / 4,
            )
            .recheck_after
            .is_some(),
            "a recheck that couldn't be scheduled is asked for again"
        );
        let done = hold.note(entries(&[]), always_shown, left + AUTO_PIP_FULL_SCREEN_TAIL);
        assert!(!done.held && done.recheck_after.is_none());
    }

    #[test]
    fn a_delayed_native_exit_gets_a_fresh_hold_after_the_page_left() {
        let start = Instant::now();
        let mut hold = FullScreenPipHold::default();
        hold.note(entries(&[("video", "tv")]), always_shown, start);
        let left = start + AUTO_PIP_FULL_SCREEN_ENTRY;
        hold.note(Vec::new(), always_shown, left);
        let back = left + AUTO_PIP_FULL_SCREEN_TAIL * 2;
        assert!(!hold.note(Vec::new(), always_shown, back).held);
        hold.hold_for_window_exit(
            &WindowId::new("video"),
            always_shown,
            back,
            AUTO_PIP_FULL_SCREEN_TAIL,
        );
        let exiting = hold.note(Vec::new(), always_shown, back);
        assert!(exiting.held && !exiting.began);
        assert_eq!(exiting.recheck_after, Some(AUTO_PIP_FULL_SCREEN_TAIL));
        assert_eq!(
            hold.note(Vec::new(), always_shown, back).recheck_after,
            None
        );
        let switched_mid_exit = hold.note(
            Vec::new(),
            |window, tab| !(window.as_str() == "video" && tab.as_str() == "tv"),
            back + Duration::from_millis(500),
        );
        assert!(!switched_mid_exit.held);
        assert_eq!(switched_mid_exit.recheck_after, None);

        let after_switch = back + Duration::from_millis(600);
        hold.hold_for_window_exit(
            &WindowId::new("video"),
            |window, tab| !(window.as_str() == "video" && tab.as_str() == "tv"),
            after_switch,
            AUTO_PIP_FULL_SCREEN_TAIL,
        );
        assert!(
            !hold
                .note(
                    Vec::new(),
                    |window, tab| !(window.as_str() == "video" && tab.as_str() == "tv"),
                    after_switch,
                )
                .held
        );

        let second = back + AUTO_PIP_FULL_SCREEN_TAIL * 2;
        hold.hold_for_window_exit(
            &WindowId::new("video"),
            always_shown,
            second,
            AUTO_PIP_FULL_SCREEN_TAIL,
        );
        assert!(hold.note(Vec::new(), always_shown, second).held);
        assert!(
            !hold
                .note(Vec::new(), always_shown, second + AUTO_PIP_FULL_SCREEN_TAIL)
                .held
        );
    }

    #[test]
    fn a_second_window_going_full_screen_starts_its_own_hold() {
        let start = Instant::now();
        let mut hold = FullScreenPipHold::default();
        hold.note(entries(&[("a", "ta")]), always_shown, start);
        let a_settled = start + AUTO_PIP_FULL_SCREEN_ENTRY + Duration::from_millis(1);
        assert!(
            !hold
                .note(entries(&[("a", "ta")]), always_shown, a_settled)
                .held
        );
        let b_enters = hold.note(
            entries(&[("b", "tb"), ("a", "ta")]),
            always_shown,
            a_settled,
        );
        assert!(b_enters.held && b_enters.began, "window b's move is held");
        assert_eq!(b_enters.recheck_after, Some(AUTO_PIP_FULL_SCREEN_ENTRY));
        let a_leaves = hold.note(
            entries(&[("b", "tb")]),
            always_shown,
            a_settled + Duration::from_millis(100),
        );
        assert!(a_leaves.held && !a_leaves.began);
        assert_eq!(
            a_leaves.recheck_after,
            Some(AUTO_PIP_FULL_SCREEN_ENTRY - Duration::from_millis(100)),
            "a shorter move never cuts a longer one short"
        );
        let both_settled = a_settled + AUTO_PIP_FULL_SCREEN_ENTRY;
        assert!(
            !hold
                .note(entries(&[("b", "tb")]), always_shown, both_settled)
                .held
        );
    }

    #[test]
    fn switching_away_from_a_full_screen_tab_does_not_hold_auto_pip() {
        let start = Instant::now();
        let mut hold = FullScreenPipHold::default();
        hold.note(entries(&[("a", "ta")]), always_shown, start);
        let settled = start + AUTO_PIP_FULL_SCREEN_ENTRY;
        assert!(
            !hold
                .note(entries(&[("a", "ta")]), always_shown, settled)
                .held
        );
        let switched = hold.note(
            entries(&[]),
            |window, tab| !(window.as_str() == "a" && tab.as_str() == "ta"),
            settled + Duration::from_secs(5),
        );
        assert!(!switched.held);
        assert!(!switched.began);
        assert_eq!(switched.recheck_after, None);
    }

    #[test]
    fn switching_away_during_full_screen_entry_or_exit_releases_only_that_windows_hold() {
        let start = Instant::now();
        let mut hold = FullScreenPipHold::default();
        hold.note(entries(&[("a", "ta")]), always_shown, start);
        let left_during_entry = hold.note(
            entries(&[]),
            |window, tab| !(window.as_str() == "a" && tab.as_str() == "ta"),
            start + Duration::from_millis(500),
        );
        assert!(!left_during_entry.held);
        assert_eq!(left_during_entry.recheck_after, None);

        let t1 = start + Duration::from_secs(10);
        hold.note(entries(&[("a", "ta")]), always_shown, t1);
        let t2 = t1 + AUTO_PIP_FULL_SCREEN_ENTRY;
        assert!(!hold.note(entries(&[("a", "ta")]), always_shown, t2).held);
        assert!(
            hold.note(entries(&[]), always_shown, t2 + Duration::from_secs(1))
                .held
        );
        let left_during_tail = hold.note(
            entries(&[]),
            |window, tab| !(window.as_str() == "a" && tab.as_str() == "ta"),
            t2 + Duration::from_millis(1500),
        );
        assert!(!left_during_tail.held);
        assert_eq!(left_during_tail.recheck_after, None);

        let t3 = start + Duration::from_secs(30);
        hold.note(entries(&[("b", "tb")]), always_shown, t3);
        let t4 = t3 + Duration::from_secs(1);
        hold.note(entries(&[("a", "ta"), ("b", "tb")]), always_shown, t4);
        let a_switches = hold.note(
            entries(&[("b", "tb")]),
            |window, tab| !(window.as_str() == "a" && tab.as_str() == "ta"),
            t4 + Duration::from_millis(200),
        );
        assert!(a_switches.held);
        assert_eq!(
            a_switches.recheck_after,
            Some(AUTO_PIP_FULL_SCREEN_ENTRY - Duration::from_millis(1200))
        );
    }
}
