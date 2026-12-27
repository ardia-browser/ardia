use crate::epoch::EngineEpoch;
use crate::surface::SurfaceFrame;

pub const MAX_VISIBLE_TABS: usize = if cfg!(kani) { 2 } else { 16 };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabSet {
    ids: [u64; MAX_VISIBLE_TABS],
    len: usize,
}

impl TabSet {
    pub const EMPTY: TabSet = TabSet {
        ids: [0; MAX_VISIBLE_TABS],
        len: 0,
    };

    pub fn new(tabs: &[u64]) -> Option<Self> {
        let mut set = Self::EMPTY;
        set.ids.get_mut(..tabs.len())?.copy_from_slice(tabs);
        set.len = tabs.len();
        Some(set)
    }

    pub fn iter(&self) -> impl Iterator<Item = u64> {
        self.ids.iter().take(self.len).copied()
    }

    pub fn contains(&self, tab: u64) -> bool {
        self.iter().any(|held| held == tab)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn keep(&self, wanted: impl Fn(u64) -> bool) -> TabSet {
        let mut kept = Self::EMPTY;
        let wanted = self.iter().filter(|tab| wanted(*tab));
        for (slot, tab) in kept.ids.iter_mut().zip(wanted) {
            *slot = tab;
            kept.len += 1;
        }
        kept
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HotSwapConfig {
    pub ready_timeout_ms: u64,
    pub surface_timeout_ms: u64,
    pub drain_timeout_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotSwapState {
    Steady {
        active: EngineEpoch,
    },
    WarmingStandby {
        active: EngineEpoch,
        standby: EngineEpoch,
        replay_tabs: TabSet,
        deadline_ms: u64,
    },
    CutoverPending {
        active: EngineEpoch,
        standby: EngineEpoch,
        visible: TabSet,
        awaiting: TabSet,
        deadline_ms: u64,
    },
    DrainingOld {
        active: EngineEpoch,
        retiring: EngineEpoch,
        deadline_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotSwapInput {
    Visible(TabSet),
    Ready { epoch: EngineEpoch },
    Surface(SurfaceFrame),
    Lost { epoch: EngineEpoch },
    Cancel,
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbortReason {
    StandbyLost,
    TimedOut,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotSwapOutcome {
    Completed,
    Promoted { tabs_replayed: bool },
    Aborted(AbortReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotSwapAction {
    None,
    SpawnStandby(EngineEpoch),
    ReplayTabs(EngineEpoch, TabSet),
    CutOverTo(EngineEpoch),
    KillAndFinish(EngineEpoch, HotSwapOutcome),
    KillAndRecover(EngineEpoch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotSwapError {
    AlreadyInProgress,
    NoActiveEngine,
    EpochsExhausted,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HotSwap {
    config: HotSwapConfig,
    state: HotSwapState,
    last_issued: EngineEpoch,
    active_lost: bool,
}

impl HotSwap {
    pub fn new(config: HotSwapConfig, active: EngineEpoch) -> Self {
        Self {
            config,
            state: HotSwapState::Steady { active },
            last_issued: active,
            active_lost: active == EngineEpoch::NONE,
        }
    }

    pub fn state(&self) -> HotSwapState {
        self.state
    }

    pub fn last_issued(&self) -> EngineEpoch {
        self.last_issued
    }

    pub fn active(&self) -> EngineEpoch {
        self.engines().0
    }

    pub fn live_epochs(&self) -> [Option<EngineEpoch>; 2] {
        let (active, other) = self.engines();
        [(!self.active_lost).then_some(active), other]
    }

    fn engines(&self) -> (EngineEpoch, Option<EngineEpoch>) {
        match self.state {
            HotSwapState::Steady { active } => (active, None),
            HotSwapState::WarmingStandby {
                active, standby, ..
            }
            | HotSwapState::CutoverPending {
                active, standby, ..
            } => (active, Some(standby)),
            HotSwapState::DrainingOld {
                active, retiring, ..
            } => (active, Some(retiring)),
        }
    }

    pub fn request(&mut self, now_ms: u64, tabs: TabSet) -> Result<HotSwapAction, HotSwapError> {
        let HotSwapState::Steady { active } = self.state else {
            return Err(HotSwapError::AlreadyInProgress);
        };
        if self.active_lost {
            return Err(HotSwapError::NoActiveEngine);
        }
        let issued = self.last_issued.next();
        let standby = issued.ok_or(HotSwapError::EpochsExhausted)?;
        self.last_issued = standby;
        self.state = HotSwapState::WarmingStandby {
            active,
            standby,
            replay_tabs: tabs,
            deadline_ms: now_ms.saturating_add(self.config.ready_timeout_ms),
        };
        Ok(HotSwapAction::SpawnStandby(standby))
    }

    pub fn adopt(&mut self, recovered: EngineEpoch) -> bool {
        match &mut self.state {
            HotSwapState::Steady { active } | HotSwapState::DrainingOld { active, .. }
                if self.active_lost && recovered > self.last_issued =>
            {
                *active = recovered;
            }
            _ => return false,
        }
        self.last_issued = recovered;
        self.active_lost = false;
        true
    }

    pub fn step(&mut self, now_ms: u64, input: HotSwapInput) -> HotSwapAction {
        let (active, other) = self.engines();
        match input {
            HotSwapInput::Lost { epoch } if other == Some(epoch) => {
                self.drop_other(AbortReason::StandbyLost)
            }
            HotSwapInput::Lost { epoch } if epoch == active && !self.active_lost => {
                self.lose_active()
            }
            HotSwapInput::Cancel if !self.is_draining() => self.drop_other(AbortReason::Cancelled),
            _ if self.is_overdue(now_ms) => self.drop_other(AbortReason::TimedOut),
            HotSwapInput::Visible(tabs) => self.show(now_ms, tabs),
            HotSwapInput::Ready { epoch } if other == Some(epoch) => self.ready(now_ms, epoch),
            HotSwapInput::Surface(frame) if other == Some(frame.epoch) => self.paint(now_ms, frame),
            _ => HotSwapAction::None,
        }
    }

    fn is_draining(&self) -> bool {
        matches!(self.state, HotSwapState::DrainingOld { .. })
    }

    fn is_overdue(&self, now_ms: u64) -> bool {
        match self.state {
            HotSwapState::Steady { .. } => false,
            HotSwapState::WarmingStandby { deadline_ms, .. }
            | HotSwapState::CutoverPending { deadline_ms, .. }
            | HotSwapState::DrainingOld { deadline_ms, .. } => now_ms >= deadline_ms,
        }
    }

    fn show(&mut self, now_ms: u64, tabs: TabSet) -> HotSwapAction {
        match &mut self.state {
            HotSwapState::WarmingStandby { replay_tabs, .. } => *replay_tabs = tabs,
            HotSwapState::CutoverPending {
                visible, awaiting, ..
            } => {
                let added = tabs.keep(|tab| !visible.contains(tab));
                *awaiting = tabs.keep(|tab| added.contains(tab) || awaiting.contains(tab));
                *visible = tabs;
                return self.replay_or_cut_over(now_ms, added);
            }
            _ => {}
        }
        HotSwapAction::None
    }

    fn ready(&mut self, now_ms: u64, standby: EngineEpoch) -> HotSwapAction {
        let HotSwapState::WarmingStandby {
            active,
            replay_tabs,
            ..
        } = self.state
        else {
            return HotSwapAction::None;
        };
        self.state = HotSwapState::CutoverPending {
            active,
            standby,
            visible: replay_tabs,
            awaiting: replay_tabs,
            deadline_ms: now_ms.saturating_add(self.config.surface_timeout_ms),
        };
        self.replay_or_cut_over(now_ms, replay_tabs)
    }

    fn paint(&mut self, now_ms: u64, frame: SurfaceFrame) -> HotSwapAction {
        let (width, height) = frame.handle.size();
        if width.min(height) > 0
            && let HotSwapState::CutoverPending { awaiting, .. } = &mut self.state
        {
            *awaiting = awaiting.keep(|tab| tab != frame.tab);
        }
        self.replay_or_cut_over(now_ms, TabSet::EMPTY)
    }

    fn replay_or_cut_over(&mut self, now_ms: u64, replay: TabSet) -> HotSwapAction {
        match self.state {
            HotSwapState::CutoverPending {
                active,
                standby,
                awaiting,
                ..
            } if awaiting.is_empty() => {
                self.state = HotSwapState::DrainingOld {
                    active: standby,
                    retiring: active,
                    deadline_ms: now_ms.saturating_add(self.config.drain_timeout_ms),
                };
                HotSwapAction::CutOverTo(standby)
            }
            HotSwapState::CutoverPending { standby, .. } if !replay.is_empty() => {
                HotSwapAction::ReplayTabs(standby, replay)
            }
            _ => HotSwapAction::None,
        }
    }

    fn lose_active(&mut self) -> HotSwapAction {
        let (active, other) = self.engines();
        match other {
            Some(standby) if !self.is_draining() => {
                let tabs_replayed = matches!(self.state, HotSwapState::CutoverPending { .. });
                self.state = HotSwapState::Steady { active: standby };
                HotSwapAction::KillAndFinish(active, HotSwapOutcome::Promoted { tabs_replayed })
            }
            _ => {
                self.active_lost = true;
                HotSwapAction::KillAndRecover(active)
            }
        }
    }

    fn drop_other(&mut self, reason: AbortReason) -> HotSwapAction {
        let outcome = if self.is_draining() {
            HotSwapOutcome::Completed
        } else {
            HotSwapOutcome::Aborted(reason)
        };
        let (active, Some(other)) = self.engines() else {
            return HotSwapAction::None;
        };
        self.state = HotSwapState::Steady { active };
        HotSwapAction::KillAndFinish(other, outcome)
    }
}

#[cfg(any(test, kani))]
mod model {
    use super::*;
    use crate::surface::SurfaceHandle;

    pub const MAX_WAIT_MS: u64 = 2;

    #[derive(Clone, Copy, Debug)]
    pub enum Event {
        Request(TabSet),
        Adopt(EngineEpoch),
        Step(HotSwapInput),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub struct World {
        pub swap: HotSwap,
        pub now_ms: u64,
        live: u64,
        visible: TabSet,
        painted: [bool; 3],
    }

    pub fn tabs(ids: &[u64]) -> TabSet {
        TabSet::new(ids).unwrap_or(TabSet::EMPTY)
    }

    pub fn surface(epoch: EngineEpoch, tab: u64, size: (u32, u32)) -> HotSwapInput {
        HotSwapInput::Surface(SurfaceFrame {
            epoch,
            tab,
            frame_seq: 1,
            handle: SurfaceHandle::MacOsCaContext {
                context_id: 7,
                width: size.0,
                height: size.1,
                scale_bits: 0,
            },
        })
    }

    fn bit(epoch: EngineEpoch) -> u64 {
        1 << epoch.0
    }

    impl World {
        pub fn new(config: HotSwapConfig, now_ms: u64) -> Self {
            let active = EngineEpoch(1);
            Self {
                swap: HotSwap::new(config, active),
                now_ms,
                live: bit(active),
                visible: TabSet::EMPTY,
                painted: [false; 3],
            }
        }

        fn is_swapping(&self) -> bool {
            matches!(
                self.swap.state,
                HotSwapState::WarmingStandby { .. } | HotSwapState::CutoverPending { .. }
            )
        }

        fn observe(&mut self, input: HotSwapInput) {
            match input {
                HotSwapInput::Lost { epoch } => self.live &= !bit(epoch),
                HotSwapInput::Visible(tabs) if self.is_swapping() => {
                    self.visible = tabs;
                    for (tab, painted) in (0..).zip(self.painted.iter_mut()) {
                        *painted &= tabs.contains(tab);
                    }
                }
                HotSwapInput::Surface(frame) if !matches!(frame.handle.size(), (0, _) | (_, 0)) => {
                    if let HotSwapState::CutoverPending { standby, .. } = self.swap.state
                        && standby == frame.epoch
                    {
                        for (tab, painted) in (0..).zip(self.painted.iter_mut()) {
                            *painted |= tab == frame.tab;
                        }
                    }
                }
                _ => {}
            }
        }

        pub fn apply(&mut self, event: Event) -> HotSwapAction {
            let active = self.swap.active();
            let issued = self.swap.last_issued();
            let overdue = self.swap.is_overdue(self.now_ms);
            let was_steady = matches!(self.swap.state, HotSwapState::Steady { .. });
            let mut may_change_active = false;
            let action = match event {
                Event::Request(tabs) => match self.swap.request(self.now_ms, tabs) {
                    Ok(action) => {
                        assert!(was_steady && self.live == bit(active));
                        self.visible = tabs;
                        action
                    }
                    Err(error) => {
                        assert_eq!(error == HotSwapError::AlreadyInProgress, !was_steady);
                        HotSwapAction::None
                    }
                },
                Event::Adopt(epoch) => {
                    if self.swap.adopt(epoch) {
                        assert!(epoch > issued && self.live & bit(active) == 0);
                        self.live |= bit(epoch);
                        may_change_active = true;
                    }
                    HotSwapAction::None
                }
                Event::Step(input) => {
                    self.observe(input);
                    self.swap.step(self.now_ms, input)
                }
            };
            match action {
                HotSwapAction::None => {}
                HotSwapAction::SpawnStandby(epoch) => {
                    assert!(epoch > issued);
                    self.live |= bit(epoch);
                }
                HotSwapAction::ReplayTabs(epoch, tabs) => {
                    assert!(!overdue && self.live & bit(epoch) != 0 && !tabs.is_empty());
                }
                HotSwapAction::CutOverTo(epoch) => {
                    assert!(!overdue);
                    assert!(epoch == self.swap.active() && self.live & bit(epoch) != 0);
                    for (tab, painted) in (0..).zip(self.painted) {
                        assert!(painted || !self.visible.contains(tab));
                    }
                    may_change_active = true;
                }
                HotSwapAction::KillAndFinish(epoch, outcome) => {
                    self.live &= !bit(epoch);
                    may_change_active = matches!(outcome, HotSwapOutcome::Promoted { .. });
                    assert_eq!(may_change_active, epoch == active);
                    assert!(matches!(self.swap.state, HotSwapState::Steady { .. }));
                }
                HotSwapAction::KillAndRecover(epoch) => {
                    assert_eq!(epoch, active);
                    self.live &= !bit(epoch);
                }
            }
            if !self.is_swapping() {
                self.visible = TabSet::EMPTY;
                self.painted = [false; 3];
            }
            assert!(self.swap.active() >= active);
            assert_eq!(self.swap.active() != active, may_change_active);
            let mut claimed = 0;
            for epoch in self.swap.live_epochs().into_iter().flatten() {
                assert_eq!(claimed & bit(epoch), 0);
                claimed |= bit(epoch);
            }
            assert_eq!(claimed, self.live);
            action
        }

        pub fn settle(&mut self) {
            self.now_ms = self.now_ms.saturating_add(MAX_WAIT_MS);
            self.apply(Event::Step(HotSwapInput::Tick));
            assert!(matches!(self.swap.state, HotSwapState::Steady { .. }));
            assert_eq!(self.live & !bit(self.swap.active()), 0);
        }
    }
}

#[cfg(kani)]
mod proofs {
    use super::model::{Event, MAX_WAIT_MS, World, surface, tabs};
    use super::*;

    const STEPS: u64 = 6;

    fn any_wait() -> u64 {
        kani::any_where(|wait: &u64| *wait <= MAX_WAIT_MS)
    }

    fn any_tabs() -> TabSet {
        match kani::any::<u8>() % 4 {
            0 => TabSet::EMPTY,
            1 => tabs(&[1]),
            2 => tabs(&[2]),
            _ => tabs(&[1, 2]),
        }
    }

    fn any_event() -> Event {
        let epoch = EngineEpoch(kani::any_where(|epoch: &u64| *epoch <= STEPS + 2));
        match kani::any::<u8>() % 8 {
            0 => Event::Request(any_tabs()),
            1 => Event::Adopt(epoch),
            2 => Event::Step(HotSwapInput::Visible(any_tabs())),
            3 => Event::Step(HotSwapInput::Ready { epoch }),
            4 => Event::Step(surface(
                epoch,
                kani::any_where(|tab: &u64| *tab <= 2),
                (kani::any(), kani::any()),
            )),
            5 => Event::Step(HotSwapInput::Lost { epoch }),
            6 => Event::Step(HotSwapInput::Cancel),
            _ => Event::Step(HotSwapInput::Tick),
        }
    }

    fn any_walk() -> World {
        let config = HotSwapConfig {
            ready_timeout_ms: any_wait(),
            surface_timeout_ms: any_wait(),
            drain_timeout_ms: any_wait(),
        };
        let mut world = World::new(config, kani::any());
        for _ in 0..STEPS {
            world.now_ms = world.now_ms.saturating_add(any_wait());
            world.apply(any_event());
        }
        world
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn a_swap_keeps_two_engines_at_most_and_never_moves_the_active_epoch_back() {
        any_walk();
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn every_swap_settles_at_its_deadline_without_a_leaked_engine() {
        any_walk().settle();
    }
}

#[cfg(test)]
mod tests {
    use super::model::{Event, MAX_WAIT_MS, World, surface, tabs};
    use super::*;
    use std::collections::HashSet;

    const SIZE: (u32, u32) = (800, 600);
    const DEPTH: usize = 10;
    const ONE: EngineEpoch = EngineEpoch(1);
    const TWO: EngineEpoch = EngineEpoch(2);
    const THREE: EngineEpoch = EngineEpoch(3);
    const CONFIG: HotSwapConfig = HotSwapConfig {
        ready_timeout_ms: MAX_WAIT_MS,
        surface_timeout_ms: MAX_WAIT_MS,
        drain_timeout_ms: MAX_WAIT_MS,
    };

    fn events(last_issued: EngineEpoch) -> Vec<Event> {
        let mut inputs = vec![
            HotSwapInput::Cancel,
            HotSwapInput::Tick,
            HotSwapInput::Visible(TabSet::EMPTY),
            HotSwapInput::Visible(tabs(&[1])),
            HotSwapInput::Visible(tabs(&[2])),
            HotSwapInput::Visible(tabs(&[1, 2])),
            surface(last_issued, 1, (0, 600)),
            surface(last_issued, 1, (800, 0)),
        ];
        for epoch in (1..=last_issued.0 + 1).map(EngineEpoch) {
            inputs.extend([
                HotSwapInput::Ready { epoch },
                HotSwapInput::Lost { epoch },
                surface(epoch, 1, SIZE),
                surface(epoch, 2, SIZE),
            ]);
        }
        let mut events: Vec<Event> = inputs.into_iter().map(Event::Step).collect();
        events.extend([
            Event::Request(TabSet::EMPTY),
            Event::Request(tabs(&[1])),
            Event::Request(tabs(&[1, 2])),
            Event::Adopt(last_issued),
            Event::Adopt(EngineEpoch(last_issued.0 + 1)),
        ]);
        events
    }

    #[test]
    fn every_reachable_state_keeps_its_promises_and_settles_at_the_deadline() {
        let start = World::new(CONFIG, 0);
        let mut seen = HashSet::from([start.clone()]);
        let mut frontier = vec![start];
        let mut actions = HashSet::new();
        for _ in 0..DEPTH {
            let mut next = Vec::new();
            for world in frontier {
                world.clone().settle();
                for wait_ms in [0, 1] {
                    for event in events(world.swap.last_issued()) {
                        let mut after = world.clone();
                        after.now_ms += wait_ms;
                        actions.insert(after.apply(event));
                        if seen.insert(after.clone()) {
                            next.push(after);
                        }
                    }
                }
            }
            frontier = next;
        }
        for world in &mut frontier {
            world.settle();
        }
        for outcome in [
            HotSwapOutcome::Completed,
            HotSwapOutcome::Promoted {
                tabs_replayed: false,
            },
            HotSwapOutcome::Promoted {
                tabs_replayed: true,
            },
            HotSwapOutcome::Aborted(AbortReason::StandbyLost),
            HotSwapOutcome::Aborted(AbortReason::TimedOut),
            HotSwapOutcome::Aborted(AbortReason::Cancelled),
        ] {
            assert!(actions.iter().any(
                |action| matches!(action, HotSwapAction::KillAndFinish(_, seen) if *seen == outcome)
            ));
        }
        assert!(actions.contains(&HotSwapAction::KillAndRecover(ONE)));
    }

    #[test]
    fn the_old_engine_stays_on_screen_until_every_visible_tab_has_painted() {
        let mut swap = HotSwap::new(CONFIG, ONE);
        let both = tabs(&[1, 2]);
        assert_eq!(swap.request(0, both), Ok(HotSwapAction::SpawnStandby(TWO)));
        assert_eq!(swap.request(0, both), Err(HotSwapError::AlreadyInProgress));
        assert_eq!(
            swap.step(1, HotSwapInput::Ready { epoch: TWO }),
            HotSwapAction::ReplayTabs(TWO, both)
        );
        for early in [
            surface(ONE, 2, SIZE),
            surface(TWO, 1, SIZE),
            surface(TWO, 2, (800, 0)),
            surface(TWO, 9, SIZE),
        ] {
            assert_eq!(swap.step(1, early), HotSwapAction::None);
            assert_eq!(swap.active(), ONE);
        }
        assert_eq!(
            swap.step(1, surface(TWO, 2, SIZE)),
            HotSwapAction::CutOverTo(TWO)
        );
        assert_eq!(swap.live_epochs(), [Some(TWO), Some(ONE)]);
        assert_eq!(
            swap.step(2, HotSwapInput::Lost { epoch: ONE }),
            HotSwapAction::KillAndFinish(ONE, HotSwapOutcome::Completed)
        );
        assert_eq!(swap.state(), HotSwapState::Steady { active: TWO });
    }

    #[test]
    fn switching_tabs_mid_swap_waits_for_the_new_tab_and_forgets_the_old_one() {
        let mut swap = HotSwap::new(CONFIG, ONE);
        assert!(swap.request(0, tabs(&[1, 2])).is_ok());
        swap.step(0, HotSwapInput::Ready { epoch: TWO });
        swap.step(0, surface(TWO, 1, SIZE));
        assert_eq!(
            swap.step(0, HotSwapInput::Visible(tabs(&[1, 3]))),
            HotSwapAction::ReplayTabs(TWO, tabs(&[3]))
        );
        assert_eq!(
            swap.step(0, HotSwapInput::Visible(tabs(&[1]))),
            HotSwapAction::CutOverTo(TWO)
        );
    }

    #[test]
    fn a_failed_standby_never_lends_its_epoch_to_the_next_one() {
        let mut swap = HotSwap::new(CONFIG, ONE);
        assert!(swap.request(0, tabs(&[1])).is_ok());
        assert_eq!(
            swap.step(MAX_WAIT_MS, HotSwapInput::Tick),
            HotSwapAction::KillAndFinish(TWO, HotSwapOutcome::Aborted(AbortReason::TimedOut))
        );
        assert_eq!(swap.live_epochs(), [Some(ONE), None]);
        assert_eq!(
            swap.request(3, tabs(&[1])),
            Ok(HotSwapAction::SpawnStandby(THREE))
        );
        swap.step(3, HotSwapInput::Ready { epoch: THREE });
        assert_eq!(swap.step(3, surface(TWO, 1, SIZE)), HotSwapAction::None);
        assert_eq!(swap.active(), ONE);
    }

    #[test]
    fn progress_that_arrives_after_the_deadline_aborts_even_before_a_tick() {
        for late in [
            HotSwapInput::Visible(TabSet::EMPTY),
            surface(TWO, 1, SIZE),
            HotSwapInput::Tick,
        ] {
            let mut swap = HotSwap::new(CONFIG, ONE);
            assert!(swap.request(0, tabs(&[1])).is_ok());
            swap.step(1, HotSwapInput::Ready { epoch: TWO });
            assert_eq!(
                swap.step(1 + MAX_WAIT_MS, late),
                HotSwapAction::KillAndFinish(TWO, HotSwapOutcome::Aborted(AbortReason::TimedOut))
            );
        }
        let mut swap = HotSwap::new(CONFIG, ONE);
        assert!(swap.request(0, tabs(&[1])).is_ok());
        assert_eq!(
            swap.step(MAX_WAIT_MS, HotSwapInput::Ready { epoch: TWO }),
            HotSwapAction::KillAndFinish(TWO, HotSwapOutcome::Aborted(AbortReason::TimedOut))
        );
    }

    #[test]
    fn losing_both_engines_waits_for_the_supervisor() {
        let mut swap = HotSwap::new(CONFIG, ONE);
        assert!(swap.request(0, tabs(&[1])).is_ok());
        assert_eq!(
            swap.step(0, HotSwapInput::Lost { epoch: ONE }),
            HotSwapAction::KillAndFinish(
                ONE,
                HotSwapOutcome::Promoted {
                    tabs_replayed: false
                }
            )
        );
        assert_eq!(
            swap.step(0, HotSwapInput::Lost { epoch: TWO }),
            HotSwapAction::KillAndRecover(TWO)
        );
        assert_eq!(swap.live_epochs(), [None, None]);
        assert_eq!(
            swap.request(0, tabs(&[1])),
            Err(HotSwapError::NoActiveEngine)
        );
        assert!(!swap.adopt(TWO));
        assert!(swap.adopt(THREE));
        assert_eq!(swap.live_epochs(), [Some(THREE), None]);
    }

    #[test]
    fn a_swap_that_cannot_start_changes_nothing() {
        let mut swap = HotSwap::new(CONFIG, EngineEpoch(u64::MAX));
        let before = swap.clone();
        assert_eq!(
            swap.request(0, TabSet::EMPTY),
            Err(HotSwapError::EpochsExhausted)
        );
        assert_eq!(swap, before);
        assert_eq!(TabSet::new(&[1; MAX_VISIBLE_TABS + 1]), None);
    }
}
