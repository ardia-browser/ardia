pub use crate::platform::little_space::*;

pub const SPACE_SWITCH_TIMEOUT_MS: u64 = 700;
pub const SPACE_SWITCH_RETRY_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceCandidate<T> {
    pub handle: T,
    pub visible: bool,
    pub miniaturized: bool,
    pub on_active_space: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceTarget<T> {
    StayOnActiveSpace(T),
    SwitchTo(T),
    None,
}

impl<T> SpaceTarget<T> {
    pub fn handle(&self) -> Option<&T> {
        match self {
            Self::StayOnActiveSpace(handle) | Self::SwitchTo(handle) => Some(handle),
            Self::None => None,
        }
    }

    pub fn switch_destination(&self) -> Option<&T> {
        match self {
            Self::SwitchTo(handle) => Some(handle),
            Self::StayOnActiveSpace(_) | Self::None => None,
        }
    }
}

pub fn pick_browser_space_target<T>(
    app_hidden: bool,
    candidates: impl IntoIterator<Item = SpaceCandidate<T>>,
) -> SpaceTarget<T> {
    if app_hidden {
        return candidates
            .into_iter()
            .find(|c| !c.miniaturized)
            .map_or(SpaceTarget::None, |c| SpaceTarget::SwitchTo(c.handle));
    }
    let mut off_space = None;
    for candidate in candidates {
        if !candidate.visible || candidate.miniaturized {
            continue;
        }
        if candidate.on_active_space {
            return SpaceTarget::StayOnActiveSpace(candidate.handle);
        }
        if off_space.is_none() {
            off_space = Some(candidate.handle);
        }
    }
    off_space.map_or(SpaceTarget::None, SpaceTarget::SwitchTo)
}

#[derive(Clone, Copy)]
struct ActiveSwitch<T> {
    destination: T,
    retried: bool,
}

#[derive(Clone, Copy)]
pub enum SwitchEvent {
    SpaceChanged,
    Timeout { app_active: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOutcome<T> {
    Ignore,
    Complete { winner: T, deferred: Vec<T> },
    Retry { destination: T, generation: u64 },
    Cancel { survivors: Vec<T> },
}

#[derive(Clone, Default)]
pub struct SpaceSwitchMachine<T> {
    generation: u64,
    active: Option<ActiveSwitch<T>>,
    windows: Vec<T>,
}

impl<T: Copy + Eq> SpaceSwitchMachine<T> {
    pub fn begin(&mut self, little: T, destination: T) -> u64 {
        self.generation += 1;
        self.active = Some(ActiveSwitch {
            destination,
            retried: false,
        });
        self.windows.retain(|window| *window != little);
        self.windows.push(little);
        self.generation
    }

    pub fn defer_into_active(&mut self, little: T, expected_winner: Option<T>) -> bool {
        if self.active.is_none()
            || expected_winner.is_some_and(|winner| self.windows.last() != Some(&winner))
        {
            return false;
        }
        if !self.windows.contains(&little) {
            self.windows.insert(self.windows.len() - 1, little);
        }
        true
    }

    pub fn retarget_focus(&mut self, window: Option<T>) -> Result<(), Vec<T>> {
        let Some(pos) = self.windows.iter().position(|other| Some(*other) == window) else {
            return Err(self.drain());
        };
        let window = self.windows.remove(pos);
        self.windows.push(window);
        Ok(())
    }

    pub fn destination(&self, generation: u64) -> Option<T> {
        self.active
            .filter(|_| self.generation == generation)
            .map(|active| active.destination)
    }

    fn drain(&mut self) -> Vec<T> {
        self.active = None;
        std::mem::take(&mut self.windows)
    }

    pub fn finish_without_destination(&mut self, winner: T) -> Vec<T> {
        let mut survivors = self.drain();
        survivors.retain(|other| *other != winner);
        survivors
    }

    pub fn advance(
        &mut self,
        generation: u64,
        on_active_space: bool,
        event: SwitchEvent,
    ) -> SwitchOutcome<T> {
        let Some(active) = self
            .active
            .as_mut()
            .filter(|_| self.generation == generation)
        else {
            return SwitchOutcome::Ignore;
        };
        match event {
            SwitchEvent::Timeout { app_active: false } => return self.cancel(),
            SwitchEvent::SpaceChanged if !on_active_space => return SwitchOutcome::Ignore,
            SwitchEvent::Timeout { app_active: true } if !on_active_space && !active.retried => {
                active.retried = true;
                return SwitchOutcome::Retry {
                    destination: active.destination,
                    generation,
                };
            }
            _ => {}
        }
        let mut deferred = self.drain();
        deferred
            .pop()
            .map_or(SwitchOutcome::Ignore, |winner| SwitchOutcome::Complete {
                winner,
                deferred,
            })
    }

    pub fn on_window_closed(&mut self, closed: T) -> SwitchOutcome<T> {
        self.windows.retain(|window| *window != closed);
        match self.active {
            Some(active) if active.destination == closed || self.windows.is_empty() => {
                self.cancel()
            }
            _ => SwitchOutcome::Ignore,
        }
    }

    pub fn on_user_departed(&mut self, generation: u64) -> SwitchOutcome<T> {
        if self.destination(generation).is_some() {
            self.cancel()
        } else {
            SwitchOutcome::Ignore
        }
    }

    pub fn on_window_became_key(&mut self, generation: u64, window: T) -> SwitchOutcome<T> {
        let Some(destination) = self.destination(generation) else {
            return SwitchOutcome::Ignore;
        };
        if window == destination {
            return SwitchOutcome::Ignore;
        }
        match self.retarget_focus(Some(window)) {
            Ok(()) => SwitchOutcome::Ignore,
            Err(survivors) => SwitchOutcome::Cancel { survivors },
        }
    }

    fn cancel(&mut self) -> SwitchOutcome<T> {
        SwitchOutcome::Cancel {
            survivors: self.drain(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl<T: Copy + Eq> SpaceSwitchMachine<T> {
        fn pending_for(&self, window: T) -> bool {
            self.windows.contains(&window)
        }

        fn on_space_changed(&mut self, generation: u64, on_active: bool) -> SwitchOutcome<T> {
            self.advance(generation, on_active, SwitchEvent::SpaceChanged)
        }

        fn on_timeout(
            &mut self,
            generation: u64,
            app_active: bool,
            on_active: bool,
        ) -> SwitchOutcome<T> {
            self.advance(generation, on_active, SwitchEvent::Timeout { app_active })
        }
    }

    fn cand(
        handle: usize,
        visible: bool,
        miniaturized: bool,
        on_active_space: bool,
    ) -> SpaceCandidate<usize> {
        SpaceCandidate {
            handle,
            visible,
            miniaturized,
            on_active_space,
        }
    }

    #[test]
    fn prefers_active_space_browser_over_off_space_mru_browser() {
        let target = pick_browser_space_target(
            false,
            [cand(1, true, false, false), cand(2, true, false, true)]
                .into_iter()
                .chain(std::iter::from_fn(|| {
                    panic!("scanned past the active Space")
                })),
        );
        assert_eq!(target, SpaceTarget::StayOnActiveSpace(2));
        assert_eq!(target.handle(), Some(&2));
        assert_eq!(target.switch_destination(), None);
    }

    #[test]
    fn picks_mru_off_space_visible_browser_skipping_hidden_and_minimized() {
        let target = pick_browser_space_target(
            false,
            [
                cand(1, false, false, false),
                cand(2, true, true, false),
                cand(3, true, false, false),
                cand(4, true, false, false),
            ],
        );
        assert_eq!(target, SpaceTarget::SwitchTo(3));
        assert_eq!(target.handle(), Some(&3));
        assert_eq!(target.switch_destination(), Some(&3));
    }

    #[test]
    fn hidden_app_picks_mru_non_minimized_browser_for_unhide_and_switch() {
        let target = pick_browser_space_target(
            true,
            [
                cand(1, false, true, false),
                cand(2, false, false, false),
                cand(3, false, false, false),
            ],
        );
        assert_eq!(target, SpaceTarget::SwitchTo(2));
        assert_eq!(
            pick_browser_space_target(true, [cand(1, false, true, false)]),
            SpaceTarget::None
        );
    }

    #[test]
    fn no_eligible_browsers_returns_none() {
        assert_eq!(
            pick_browser_space_target::<usize>(false, []),
            SpaceTarget::None
        );
        assert_eq!(
            pick_browser_space_target(
                false,
                [cand(1, false, false, false), cand(2, true, true, true)]
            ),
            SpaceTarget::None
        );
    }

    #[test]
    fn superseding_links_keep_deferred_pending_and_carry_them_to_completion() {
        let mut machine = SpaceSwitchMachine::default();
        let g1 = machine.begin(10, 100);
        assert!(machine.pending_for(10));
        let g2 = machine.begin(20, 100);
        assert!(machine.pending_for(10));
        assert!(machine.pending_for(20));

        assert_eq!(machine.on_space_changed(g1, true), SwitchOutcome::Ignore);
        assert_eq!(machine.on_timeout(g1, true, true), SwitchOutcome::Ignore);
        assert_eq!(machine.on_space_changed(g2, false), SwitchOutcome::Ignore);
        assert_eq!(
            machine.on_space_changed(g2, true),
            SwitchOutcome::Complete {
                winner: 20,
                deferred: vec![10],
            }
        );
        assert!(!machine.pending_for(10));
        assert!(!machine.pending_for(20));
    }

    #[test]
    fn retarget_focus_promotes_deferred_window_to_winner_and_defers_into_active() {
        let mut machine = SpaceSwitchMachine::default();
        assert!(!machine.defer_into_active(10, None));
        assert_eq!(machine.retarget_focus(Some(10)), Err(vec![]));
        let g1 = machine.begin(20, 100);
        assert!(machine.defer_into_active(10, None));
        assert!(machine.pending_for(10));
        assert_eq!(machine.retarget_focus(Some(10)), Ok(()));
        assert_eq!(machine.retarget_focus(Some(10)), Ok(()));
        assert_eq!(
            machine.on_space_changed(g1, true),
            SwitchOutcome::Complete {
                winner: 10,
                deferred: vec![20],
            }
        );
    }

    #[test]
    fn deferred_open_only_joins_the_requested_winner() {
        let mut machine = SpaceSwitchMachine::default();
        assert!(!machine.defer_into_active(10, Some(99)));
        let generation = machine.begin(20, 100);
        assert!(!machine.defer_into_active(10, Some(99)));
        assert!(machine.defer_into_active(30, Some(20)));
        assert_eq!(
            machine.on_space_changed(generation, true),
            SwitchOutcome::Complete {
                winner: 20,
                deferred: vec![30],
            }
        );
    }

    #[test]
    fn explicit_focus_outside_a_switch_drains_windows_and_invalidates_callbacks() {
        for target in [Some(99), None] {
            for retry_started in [false, true] {
                let mut machine = SpaceSwitchMachine::default();
                let generation = machine.begin(10, 99);
                assert!(machine.defer_into_active(20, None));
                if retry_started {
                    assert!(matches!(
                        machine.on_timeout(generation, true, false),
                        SwitchOutcome::Retry { .. }
                    ));
                }

                assert_eq!(machine.retarget_focus(target), Err(vec![20, 10]));
                assert_eq!(
                    machine.on_space_changed(generation, true),
                    SwitchOutcome::Ignore
                );
                assert_eq!(
                    machine.on_timeout(generation, true, true),
                    SwitchOutcome::Ignore
                );
                assert!(!machine.pending_for(10));
                assert!(!machine.pending_for(20));
            }
        }
    }

    #[test]
    fn closing_winner_promotes_deferred_and_closing_deferred_drops_it_only() {
        let mut machine = SpaceSwitchMachine::default();
        let _g1 = machine.begin(10, 100);
        let g2 = machine.begin(20, 100);
        assert_eq!(machine.on_window_closed(20), SwitchOutcome::Ignore);
        assert!(!machine.pending_for(20));
        assert!(machine.pending_for(10));
        assert_eq!(
            machine.on_space_changed(g2, true),
            SwitchOutcome::Complete {
                winner: 10,
                deferred: vec![],
            }
        );

        let _g3 = machine.begin(30, 100);
        let g4 = machine.begin(40, 100);
        assert_eq!(machine.on_window_closed(30), SwitchOutcome::Ignore);
        assert!(!machine.pending_for(30));
        assert_eq!(
            machine.on_space_changed(g4, true),
            SwitchOutcome::Complete {
                winner: 40,
                deferred: vec![],
            }
        );
    }

    #[test]
    fn cancellation_and_no_destination_drain_surviving_windows_without_stranding() {
        let mut machine = SpaceSwitchMachine::default();
        let _g1 = machine.begin(10, 100);
        let g2 = machine.begin(20, 100);
        assert_eq!(
            machine.on_window_closed(100),
            SwitchOutcome::Cancel {
                survivors: vec![10, 20]
            }
        );
        assert_eq!(machine.on_space_changed(g2, true), SwitchOutcome::Ignore);

        let g3 = machine.begin(30, 100);
        let g4 = machine.begin(40, 100);
        assert_eq!(machine.on_user_departed(g3), SwitchOutcome::Ignore);
        assert_eq!(
            machine.on_user_departed(g4),
            SwitchOutcome::Cancel {
                survivors: vec![30, 40]
            }
        );
        assert_eq!(machine.on_timeout(g4, true, true), SwitchOutcome::Ignore);

        let _g5 = machine.begin(50, 100);
        assert_eq!(machine.finish_without_destination(60), vec![50]);
        assert!(!machine.pending_for(50));
    }

    #[test]
    fn timeout_aborts_when_inactive_and_retries_once_before_fallback() {
        let mut machine = SpaceSwitchMachine::default();
        let g1 = machine.begin(10, 100);
        assert_eq!(
            machine.on_timeout(g1, false, false),
            SwitchOutcome::Cancel {
                survivors: vec![10]
            }
        );

        let g2 = machine.begin(20, 100);
        assert_eq!(
            machine.on_timeout(g2, true, false),
            SwitchOutcome::Retry {
                destination: 100,
                generation: g2,
            }
        );
        assert!(machine.pending_for(20));
        assert_eq!(
            machine.on_space_changed(g2, true),
            SwitchOutcome::Complete {
                winner: 20,
                deferred: vec![],
            }
        );

        let g3 = machine.begin(30, 100);
        assert_eq!(
            machine.on_timeout(g3, true, false),
            SwitchOutcome::Retry {
                destination: 100,
                generation: g3,
            }
        );
        assert_eq!(
            machine.on_timeout(g3, true, false),
            SwitchOutcome::Complete {
                winner: 30,
                deferred: vec![],
            }
        );
        assert!(!machine.pending_for(30));
    }

    #[test]
    fn native_key_change_ignores_destination_retargets_enrolled_and_cancels_for_other_windows() {
        let mut machine = SpaceSwitchMachine::default();
        let g1 = machine.begin(10, 100);
        assert!(machine.defer_into_active(20, None));
        assert_eq!(machine.on_window_became_key(g1, 100), SwitchOutcome::Ignore);
        assert_eq!(machine.on_window_became_key(g1, 20), SwitchOutcome::Ignore);
        assert_eq!(
            machine.on_space_changed(g1, true),
            SwitchOutcome::Complete {
                winner: 20,
                deferred: vec![10],
            }
        );

        for retry_started in [false, true] {
            let mut machine = SpaceSwitchMachine::default();
            let stale = machine.begin(10, 100);
            let current = machine.begin(20, 100);
            if retry_started {
                assert!(matches!(
                    machine.on_timeout(current, true, false),
                    SwitchOutcome::Retry { .. }
                ));
            }
            assert_eq!(
                machine.on_window_became_key(stale, 50),
                SwitchOutcome::Ignore
            );
            assert_eq!(
                machine.on_window_became_key(current, 100),
                SwitchOutcome::Ignore
            );
            assert_eq!(
                machine.on_window_became_key(current, 50),
                SwitchOutcome::Cancel {
                    survivors: vec![10, 20]
                }
            );
            assert_eq!(
                machine.on_space_changed(current, true),
                SwitchOutcome::Ignore
            );
            assert_eq!(
                machine.on_timeout(current, true, true),
                SwitchOutcome::Ignore
            );
            assert!(!machine.pending_for(10));
            assert!(!machine.pending_for(20));
        }
    }

    #[test]
    fn exhaustive_state_space_never_focuses_closed_or_departed_or_strands_windows() {
        #[derive(Clone, Copy)]
        enum Step {
            Begin(usize),
            NoDest(usize),
            SpaceChanged(bool),
            Close(usize),
            Depart,
            Defer(usize),
            Focus(usize),
            ForegroundOpen,
            NativeKey(usize),
            Timeout(bool, bool),
        }

        let steps = [
            Step::Begin(1),
            Step::Begin(2),
            Step::NoDest(2),
            Step::SpaceChanged(false),
            Step::SpaceChanged(true),
            Step::Close(1),
            Step::Close(2),
            Step::Close(99),
            Step::Depart,
            Step::Defer(2),
            Step::Focus(1),
            Step::Focus(99),
            Step::ForegroundOpen,
            Step::NativeKey(1),
            Step::NativeKey(50),
            Step::NativeKey(99),
            Step::Timeout(false, false),
            Step::Timeout(true, false),
            Step::Timeout(true, true),
        ];

        fn explore(
            depth: usize,
            machine: &SpaceSwitchMachine<usize>,
            closed: [bool; 3],
            departed_since_begin: bool,
            steps: &[Step],
        ) {
            if depth == 0 {
                return;
            }
            for &step in steps {
                let mut next = machine.clone();
                let mut next_closed = closed;
                let mut next_departed = departed_since_begin;
                let current_gen = next.generation;
                match step {
                    Step::Begin(w) => {
                        if !next_closed[w] {
                            next.begin(w, 99);
                            next_departed = false;
                        }
                    }
                    Step::NoDest(w) => {
                        if !next_closed[w] {
                            let survivors = next.finish_without_destination(w);
                            for other in survivors {
                                assert!(!next_closed[other], "drained closed survivor");
                                assert_ne!(other, w);
                            }
                        }
                    }
                    Step::SpaceChanged(on_active) => {
                        let out = next.on_space_changed(current_gen, on_active);
                        if let SwitchOutcome::Complete { winner, deferred } = out {
                            assert!(!next_closed[winner], "focused closed window");
                            assert!(!next_departed, "focused after user departed");
                            for other in deferred {
                                assert!(!next_closed[other], "ordered closed deferred window");
                                assert_ne!(other, winner);
                            }
                        }
                    }
                    Step::Close(w) => {
                        if w < next_closed.len() {
                            next_closed[w] = true;
                        }
                        if let SwitchOutcome::Cancel { survivors } = next.on_window_closed(w) {
                            for other in survivors {
                                assert!(!next_closed[other], "cancelled with closed survivor");
                            }
                        }
                    }
                    Step::Depart => {
                        if let SwitchOutcome::Cancel { survivors } =
                            next.on_user_departed(current_gen)
                        {
                            for other in survivors {
                                assert!(!next_closed[other], "departed with closed survivor");
                            }
                        }
                        next_departed = true;
                    }
                    Step::Defer(w) => {
                        if !next_closed[w] {
                            next.defer_into_active(w, None);
                        }
                    }
                    Step::Focus(w) => {
                        if let Err(survivors) = next.retarget_focus(Some(w)) {
                            for other in survivors {
                                assert!(!next_closed[other], "drained closed survivor on focus");
                            }
                        } else {
                            assert_eq!(next.windows.last(), Some(&w));
                        }
                    }
                    Step::ForegroundOpen => {
                        let survivors = next
                            .retarget_focus(None)
                            .expect_err("new window is not enrolled");
                        assert!(survivors.iter().all(|&w| !next_closed[w]));
                        assert_eq!(
                            next.on_space_changed(current_gen, true),
                            SwitchOutcome::Ignore
                        );
                        assert_eq!(
                            next.on_timeout(current_gen, true, true),
                            SwitchOutcome::Ignore
                        );
                    }
                    Step::NativeKey(w) => {
                        let was_active = next.active.is_some();
                        let was_enrolled = next.pending_for(w);
                        let out = next.on_window_became_key(current_gen, w);
                        if !was_active || w == 99 {
                            assert_eq!(out, SwitchOutcome::Ignore);
                        } else if was_enrolled {
                            assert_eq!(out, SwitchOutcome::Ignore);
                            assert_eq!(next.windows.last(), Some(&w));
                        } else {
                            let SwitchOutcome::Cancel { survivors } = out else {
                                panic!("other native key window must cancel pending switch");
                            };
                            assert!(survivors.iter().all(|&other| !next_closed[other]));
                            assert_eq!(
                                next.on_space_changed(current_gen, true),
                                SwitchOutcome::Ignore
                            );
                            assert_eq!(
                                next.on_timeout(current_gen, true, true),
                                SwitchOutcome::Ignore
                            );
                        }
                    }
                    Step::Timeout(active, on_active) => {
                        let out = next.on_timeout(current_gen, active, on_active);
                        match out {
                            SwitchOutcome::Complete { winner, deferred } => {
                                assert!(active, "stole focus while inactive");
                                assert!(!next_closed[winner], "focused closed window on timeout");
                                assert!(!next_departed, "focused after user departed");
                                for other in deferred {
                                    assert!(!next_closed[other], "ordered closed deferred window");
                                }
                            }
                            SwitchOutcome::Cancel { survivors } => {
                                for other in survivors {
                                    assert!(!next_closed[other], "timed out with closed survivor");
                                }
                            }
                            SwitchOutcome::Ignore | SwitchOutcome::Retry { .. } => {}
                        }
                    }
                }
                assert_eq!(next.active.is_none(), next.windows.is_empty());
                assert!(next.windows.iter().all(|&w| !next_closed[w]));
                explore(depth - 1, &next, next_closed, next_departed, steps);
            }
        }

        explore(4, &SpaceSwitchMachine::default(), [false; 3], false, &steps);
    }
}
