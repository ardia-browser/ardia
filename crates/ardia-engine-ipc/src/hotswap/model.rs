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
    pub live: u64,
    pub visible: TabSet,
    pub painted: [bool; 3],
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
                        *painted |= tab == frame.tab && self.visible.contains(tab);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn is_consistent(&self) -> bool {
        let swap = &self.swap;
        let (active, other) = swap.engines();
        let latest_deadline = self.now_ms.saturating_add(MAX_WAIT_MS);
        let (visible, awaiting, phase_holds) = match swap.state {
            HotSwapState::Steady { .. } => (TabSet::EMPTY, TabSet::EMPTY, true),
            HotSwapState::WarmingStandby {
                standby,
                replay_tabs,
                deadline_ms,
                ..
            } => (
                replay_tabs,
                replay_tabs,
                standby == swap.last_issued
                    && active < standby
                    && !swap.active_lost
                    && deadline_ms <= latest_deadline,
            ),
            HotSwapState::CutoverPending {
                standby,
                visible,
                awaiting,
                deadline_ms,
                ..
            } => (
                visible,
                awaiting,
                standby == swap.last_issued
                    && active < standby
                    && !swap.active_lost
                    && !awaiting.is_empty()
                    && deadline_ms <= latest_deadline,
            ),
            HotSwapState::DrainingOld {
                retiring,
                deadline_ms,
                ..
            } => (
                TabSet::EMPTY,
                TabSet::EMPTY,
                retiring < active && deadline_ms <= latest_deadline,
            ),
        };
        let tabs_hold = (0..).zip(self.painted).all(|(tab, painted)| {
            let shown = visible.contains(tab);
            let waits = awaiting.contains(tab);
            self.visible.contains(tab) == shown && painted == (shown && !waits) && (shown || !waits)
        });
        let active_bit = if swap.active_lost { 0 } else { bit(active) };
        phase_holds
            && tabs_hold
            && active <= swap.last_issued
            && self.live == active_bit | other.map_or(0, bit)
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
        assert!(self.is_consistent());
        action
    }

    pub fn settle(&mut self) {
        self.now_ms = self.now_ms.saturating_add(MAX_WAIT_MS);
        self.apply(Event::Step(HotSwapInput::Tick));
        assert!(matches!(self.swap.state, HotSwapState::Steady { .. }));
        assert_eq!(self.live & !bit(self.swap.active()), 0);
    }
}
