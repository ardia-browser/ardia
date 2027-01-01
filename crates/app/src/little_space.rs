pub use crate::platform::little_space::*;

pub const SPACE_SWITCH_TIMEOUT_MS: u64 = 700;
pub const SPACE_SWITCH_RETRY_MS: u64 = 500;

pub(crate) fn placement_target(
    coordinator: &crate::coordinator::AppCoordinator,
    window: &state::WindowId,
    kind: state::windows::WindowKind,
    opens_in_ardia_space: bool,
) -> Option<engine::NativeWindowHandle> {
    if kind != state::windows::WindowKind::LittleArdia
        || !opens_in_ardia_space
        || !crate::little_handoff::opened_by_link(window)
    {
        return None;
    }
    target_for(coordinator, window).handle()
}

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

impl<T: Copy> SpaceTarget<T> {
    pub fn handle(self) -> Option<T> {
        match self {
            Self::StayOnActiveSpace(handle) | Self::SwitchTo(handle) => Some(handle),
            Self::None => None,
        }
    }

    pub fn switch_destination(self) -> Option<T> {
        match self {
            Self::SwitchTo(handle) => Some(handle),
            Self::StayOnActiveSpace(_) | Self::None => None,
        }
    }
}

pub fn pick_browser_space_target<T: Copy>(
    app_hidden: bool,
    candidates: &[SpaceCandidate<T>],
) -> SpaceTarget<T> {
    if app_hidden {
        return candidates
            .iter()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveSwitch<T> {
    pub generation: u64,
    pub little: T,
    pub destination: T,
    pub retried: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOutcome<T> {
    Ignore,
    Complete { winner: T, deferred: Vec<T> },
    Retry { destination: T, generation: u64 },
    FallbackFocus { winner: T, deferred: Vec<T> },
    Cancel { survivors: Vec<T> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseOutcome<T> {
    Ignore,
    KeepWaiting,
    Cancel { survivors: Vec<T> },
}

#[derive(Debug)]
pub struct SpaceSwitchMachine<T> {
    next_generation: u64,
    active: Option<ActiveSwitch<T>>,
    deferred: Vec<T>,
}

impl<T> Default for SpaceSwitchMachine<T> {
    fn default() -> Self {
        Self {
            next_generation: 0,
            active: None,
            deferred: Vec::new(),
        }
    }
}

impl<T: Copy + Eq> SpaceSwitchMachine<T> {
    fn drain_survivors(&mut self) -> Vec<T> {
        let mut survivors = std::mem::take(&mut self.deferred);
        if let Some(active) = self.active.take()
            && !survivors.contains(&active.little)
        {
            survivors.push(active.little);
        }
        survivors
    }

    pub fn begin(&mut self, little: T, destination: T) -> u64 {
        self.next_generation += 1;
        let generation = self.next_generation;
        if let Some(previous) = self.active.take()
            && previous.little != little
            && !self.deferred.contains(&previous.little)
        {
            self.deferred.push(previous.little);
        }
        self.deferred.retain(|other| *other != little);
        self.active = Some(ActiveSwitch {
            generation,
            little,
            destination,
            retried: false,
        });
        generation
    }

    pub fn pending_for(&self, little: T) -> bool {
        self.active.is_some_and(|active| active.little == little) || self.deferred.contains(&little)
    }

    pub fn defer_into_active(&mut self, little: T) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        if active.little != little && !self.deferred.contains(&little) {
            self.deferred.push(little);
        }
        true
    }

    pub fn retarget_focus(&mut self, window: Option<T>) -> Result<(), Vec<T>> {
        let Some(active) = self.active.as_mut() else {
            return Err(Vec::new());
        };
        if Some(active.little) == window {
            return Ok(());
        }
        let Some(pos) = self
            .deferred
            .iter()
            .position(|other| Some(*other) == window)
        else {
            return Err(self.on_user_departed(None).unwrap_or_default());
        };
        let previous = active.little;
        active.little = self.deferred.remove(pos);
        if !self.deferred.contains(&previous) {
            self.deferred.push(previous);
        }
        Ok(())
    }

    pub fn active(&self) -> Option<ActiveSwitch<T>> {
        self.active
    }

    pub fn finish_without_destination(&mut self, winner: T) -> Vec<T> {
        self.next_generation += 1;
        let mut survivors = self.drain_survivors();
        survivors.retain(|other| *other != winner);
        survivors
    }

    pub fn on_space_changed(
        &mut self,
        generation: u64,
        destination_on_active_space: bool,
    ) -> SwitchOutcome<T> {
        let Some(active) = self.active else {
            return SwitchOutcome::Ignore;
        };
        if active.generation != generation || !destination_on_active_space {
            return SwitchOutcome::Ignore;
        }
        self.active = None;
        let deferred = std::mem::take(&mut self.deferred);
        SwitchOutcome::Complete {
            winner: active.little,
            deferred,
        }
    }

    pub fn on_timeout(
        &mut self,
        generation: u64,
        app_active: bool,
        destination_on_active_space: bool,
    ) -> SwitchOutcome<T> {
        let Some(active) = self.active else {
            return SwitchOutcome::Ignore;
        };
        if active.generation != generation {
            return SwitchOutcome::Ignore;
        }
        if !app_active {
            self.next_generation += 1;
            return SwitchOutcome::Cancel {
                survivors: self.drain_survivors(),
            };
        }
        if destination_on_active_space {
            self.active = None;
            let deferred = std::mem::take(&mut self.deferred);
            return SwitchOutcome::Complete {
                winner: active.little,
                deferred,
            };
        }
        if !active.retried {
            if let Some(current) = self.active.as_mut() {
                current.retried = true;
            }
            return SwitchOutcome::Retry {
                destination: active.destination,
                generation,
            };
        }
        self.active = None;
        let deferred = std::mem::take(&mut self.deferred);
        SwitchOutcome::FallbackFocus {
            winner: active.little,
            deferred,
        }
    }

    pub fn on_window_closed(&mut self, closed: T) -> CloseOutcome<T> {
        let was_deferred = self.deferred.contains(&closed);
        self.deferred.retain(|other| *other != closed);
        let Some(active) = self.active else {
            return CloseOutcome::Ignore;
        };
        if active.little == closed {
            if let Some(next) = self.deferred.pop() {
                if let Some(current) = self.active.as_mut() {
                    current.little = next;
                }
                return CloseOutcome::KeepWaiting;
            }
            self.active = None;
            self.next_generation += 1;
            return CloseOutcome::Cancel {
                survivors: Vec::new(),
            };
        }
        if active.destination == closed {
            self.next_generation += 1;
            return CloseOutcome::Cancel {
                survivors: self.drain_survivors(),
            };
        }
        if was_deferred {
            CloseOutcome::KeepWaiting
        } else {
            CloseOutcome::Ignore
        }
    }

    pub fn on_user_departed(&mut self, generation: Option<u64>) -> Option<Vec<T>> {
        if let Some(expected) = generation
            && self
                .active
                .is_none_or(|active| active.generation != expected)
        {
            return None;
        }
        if self.active.is_none() && self.deferred.is_empty() {
            return None;
        }
        self.next_generation += 1;
        Some(self.drain_survivors())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            &[cand(1, true, false, false), cand(2, true, false, true)],
        );
        assert_eq!(target, SpaceTarget::StayOnActiveSpace(2));
        assert_eq!(target.handle(), Some(2));
        assert_eq!(target.switch_destination(), None);
    }

    #[test]
    fn picks_mru_off_space_visible_browser_skipping_hidden_and_minimized() {
        let target = pick_browser_space_target(
            false,
            &[
                cand(1, false, false, false),
                cand(2, true, true, false),
                cand(3, true, false, false),
                cand(4, true, false, false),
            ],
        );
        assert_eq!(target, SpaceTarget::SwitchTo(3));
        assert_eq!(target.handle(), Some(3));
        assert_eq!(target.switch_destination(), Some(3));
    }

    #[test]
    fn hidden_app_picks_mru_non_minimized_browser_for_unhide_and_switch() {
        let target = pick_browser_space_target(
            true,
            &[
                cand(1, false, true, false),
                cand(2, false, false, false),
                cand(3, false, false, false),
            ],
        );
        assert_eq!(target, SpaceTarget::SwitchTo(2));
        assert_eq!(
            pick_browser_space_target(true, &[cand(1, false, true, false)]),
            SpaceTarget::None
        );
    }

    #[test]
    fn no_eligible_browsers_returns_none() {
        assert_eq!(
            pick_browser_space_target::<usize>(false, &[]),
            SpaceTarget::None
        );
        assert_eq!(
            pick_browser_space_target(
                false,
                &[cand(1, false, false, false), cand(2, true, true, true)]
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
        assert!(!machine.defer_into_active(10));
        assert_eq!(machine.retarget_focus(Some(10)), Err(vec![]));
        let g1 = machine.begin(20, 100);
        assert!(machine.defer_into_active(10));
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
    fn explicit_focus_outside_a_switch_drains_windows_and_invalidates_callbacks() {
        for target in [Some(99), None] {
            for retry_started in [false, true] {
                let mut machine = SpaceSwitchMachine::default();
                let generation = machine.begin(10, 99);
                assert!(machine.defer_into_active(20));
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
        assert_eq!(machine.on_window_closed(20), CloseOutcome::KeepWaiting);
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
        assert_eq!(machine.on_window_closed(30), CloseOutcome::KeepWaiting);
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
            CloseOutcome::Cancel {
                survivors: vec![10, 20]
            }
        );
        assert_eq!(machine.on_space_changed(g2, true), SwitchOutcome::Ignore);

        let g3 = machine.begin(30, 100);
        let g4 = machine.begin(40, 100);
        assert_eq!(machine.on_user_departed(Some(g3)), None);
        assert_eq!(machine.on_user_departed(Some(g4)), Some(vec![30, 40]));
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
            SwitchOutcome::FallbackFocus {
                winner: 30,
                deferred: vec![],
            }
        );
        assert!(!machine.pending_for(30));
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
                let mut next = SpaceSwitchMachine {
                    next_generation: machine.next_generation,
                    active: machine.active,
                    deferred: machine.deferred.clone(),
                };
                let mut next_closed = closed;
                let mut next_departed = departed_since_begin;
                let current_gen = next.active.map_or(0, |a| a.generation);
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
                        if let CloseOutcome::Cancel { survivors } = next.on_window_closed(w) {
                            for other in survivors {
                                assert!(!next_closed[other], "cancelled with closed survivor");
                            }
                        }
                    }
                    Step::Depart => {
                        if let Some(survivors) = next.on_user_departed(Some(current_gen)) {
                            for other in survivors {
                                assert!(!next_closed[other], "departed with closed survivor");
                            }
                        }
                        next_departed = true;
                    }
                    Step::Timeout(active, on_active) => {
                        let out = next.on_timeout(current_gen, active, on_active);
                        match out {
                            SwitchOutcome::Complete { winner, deferred }
                            | SwitchOutcome::FallbackFocus { winner, deferred } => {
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
                explore(depth - 1, &next, next_closed, next_departed, steps);
            }
        }

        explore(4, &SpaceSwitchMachine::default(), [false; 3], false, &steps);
    }
}
