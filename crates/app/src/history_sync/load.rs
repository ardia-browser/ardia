use std::{sync::Arc, time::Instant};

pub(crate) enum HistoryLoadState<D = std::collections::HashSet<String>> {
    Pending(Arc<()>),
    Carrying { ticket: Arc<()>, deleted: D },
    Ready,
    RetryAt(Instant),
}

impl<D: Default> HistoryLoadState<D> {
    pub(super) fn owns(&self, ticket: &Arc<()>) -> bool {
        matches!(self, Self::Pending(current) | Self::Carrying { ticket: current, .. } if Arc::ptr_eq(current, ticket))
    }

    pub(super) fn take_deletions(&mut self, ticket: &Arc<()>) -> Option<D> {
        if !self.owns(ticket) {
            return None;
        }
        match self {
            Self::Carrying { deleted, .. } => Some(std::mem::take(deleted)),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct HistoryQuerySlot {
    active: Option<Arc<()>>,
}

impl HistoryQuerySlot {
    pub(crate) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn acquire(&mut self) -> Option<Arc<()>> {
        if self.active.is_some() {
            return None;
        }
        let token = Arc::new(());
        self.active = Some(token.clone());
        Some(token)
    }

    pub(crate) fn release(&mut self, token: &Arc<()>) -> bool {
        let Some(current) = self.active.as_ref() else {
            return false;
        };
        if !Arc::ptr_eq(current, token) {
            return false;
        }
        self.active = None;
        true
    }
}

pub(super) fn is_history_load_due<D>(state: Option<&HistoryLoadState<D>>, now: Instant) -> bool {
    match state {
        None => true,
        Some(HistoryLoadState::RetryAt(at)) => now >= *at,
        Some(_) => false,
    }
}

pub(super) fn next_due_load<'a, P, D: 'a>(
    loads: impl IntoIterator<Item = (P, Option<&'a HistoryLoadState<D>>)>,
    now: Instant,
) -> Option<P> {
    loads
        .into_iter()
        .filter(|(_, load)| is_history_load_due(*load, now))
        .min_by_key(|(_, load)| match load {
            Some(HistoryLoadState::RetryAt(at)) => Some(*at),
            _ => None,
        })
        .map(|(profile, _)| profile)
}

pub(super) fn can_rebase(removed: usize, changed: usize) -> bool {
    removed == 0 && changed != 0
}

#[cfg(any(test, kani))]
fn check(replaced: bool, previous: u8, removed: u8, changed: u8) {
    let original = Arc::new(());
    let ticket = if replaced {
        Arc::new(())
    } else {
        original.clone()
    };
    let mut state = HistoryLoadState::Carrying {
        ticket: ticket.clone(),
        deleted: removed,
    };
    assert_eq!(state.owns(&original), !replaced);
    let batch = state.take_deletions(&original);
    if replaced {
        assert!(batch.is_none());
        assert_eq!(state.take_deletions(&ticket), Some(removed));
    } else {
        let kept = previous & !batch.unwrap();
        assert_eq!(kept & removed, 0);
        assert_eq!(kept | removed, previous | removed);
        assert_eq!(state.take_deletions(&ticket), Some(0));
    }
    let ordinary = HistoryLoadState::<u8>::Pending(ticket);
    assert_eq!(ordinary.owns(&original), !replaced);
    let publish = ordinary.owns(&original) && can_rebase(removed as usize, changed as usize);
    assert_eq!(publish, !replaced && removed == 0 && changed > 0);
}

#[cfg(any(test, kani))]
fn check_query_slot(invalidated: bool, wrong_release: bool) {
    let mut slot = HistoryQuerySlot::default();
    let mut ticket = Some(HistoryLoadState::<u8>::Pending(Arc::new(())));
    let first = slot.acquire().unwrap();
    assert!(slot.is_active());
    assert!(slot.acquire().is_none());
    if invalidated {
        ticket = None;
    }
    assert!(slot.is_active());
    assert!(slot.acquire().is_none());
    if wrong_release {
        let stale = Arc::new(());
        assert!(!slot.release(&stale));
        assert!(slot.is_active());
        assert!(slot.acquire().is_none());
    }
    assert!(slot.release(&first));
    assert!(!slot.is_active());
    assert!(!slot.release(&first));
    assert_eq!(ticket.is_none(), invalidated);
    let second = slot.acquire().unwrap();
    assert!(slot.is_active());
    assert!(!slot.release(&first));
    assert!(slot.release(&second));
    assert!(!slot.is_active());
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn deletion_during_load() {
    check(kani::any(), kani::any(), kani::any(), kani::any());
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn history_query_slot_serializes_across_invalidation() {
    check_query_slot(kani::any(), kani::any());
}

#[test]
fn all_ticket_transitions() {
    for previous in 0..8 {
        for removed in 0..8 {
            for changed in 0..=3 {
                check(false, previous, removed, changed);
                check(true, previous, removed, changed);
            }
        }
    }
}

#[test]
fn slow_failures_never_starve_an_untried_or_older_retry() {
    use std::time::Duration;

    let backoff = Duration::from_secs(5);
    for seconds in [1, 5, 6, 30] {
        let mut now = Instant::now();
        let mut states: [Option<HistoryLoadState<u8>>; 3] = [None, None, None];
        let mut tried = Vec::new();
        while tried.len() < 9 {
            let loads = states.iter().map(Option::as_ref).enumerate();
            let Some(profile) = next_due_load(loads, now) else {
                now += Duration::from_secs(1);
                continue;
            };
            tried.push(profile);
            now += Duration::from_secs(seconds);
            states[profile] = Some(HistoryLoadState::RetryAt(now + backoff));
        }
        assert_eq!(tried, [0, 1, 2, 0, 1, 2, 0, 1, 2], "{seconds}s failures");
    }
}

#[test]
fn query_slot_and_backoff_state_space_never_overlap_or_spin() {
    use std::time::Duration;

    for invalidated in [false, true] {
        for wrong_release in [false, true] {
            check_query_slot(invalidated, wrong_release);
        }
    }

    #[derive(Clone, Copy)]
    enum Step {
        Pump,
        Invalidate(usize),
        FinishApplied,
        FinishError,
        FailMissingDirBound,
        AdvanceClock,
    }

    const STEPS: [Step; 6] = [
        Step::Pump,
        Step::Invalidate(0),
        Step::Invalidate(1),
        Step::FinishApplied,
        Step::FinishError,
        Step::FailMissingDirBound,
    ];

    let origin = Instant::now();
    let backoff = Duration::from_secs(5);
    let mut stack: Vec<(usize, Vec<Step>)> = vec![(0, Vec::new())];
    let mut checked = 0usize;

    while let Some((depth, trace)) = stack.pop() {
        if depth == 4 {
            let mut slot = HistoryQuerySlot::default();
            let mut states: [Option<HistoryLoadState<u8>>; 2] = [None, None];
            let mut active: Option<(usize, Arc<()>, Arc<()>)> = None;
            let mut now = origin;
            for step in trace
                .iter()
                .copied()
                .chain([Step::AdvanceClock, Step::Pump])
            {
                match step {
                    Step::Pump => {
                        if slot.is_active()
                            || states
                                .iter()
                                .any(|s| matches!(s, Some(HistoryLoadState::Pending(_))))
                        {
                            assert!(active.is_some());
                        } else if let Some(idx) =
                            next_due_load(states.iter().map(Option::as_ref).enumerate(), now)
                        {
                            let token = slot.acquire().unwrap();
                            let ticket = Arc::new(());
                            states[idx] = Some(HistoryLoadState::Pending(ticket.clone()));
                            active = Some((idx, ticket, token));
                        }
                    }
                    Step::Invalidate(idx) => {
                        if !matches!(states[idx], Some(HistoryLoadState::Carrying { .. })) {
                            states[idx] = None;
                        }
                    }
                    Step::FinishApplied => {
                        if let Some((idx, ticket, token)) = active.take() {
                            if states[idx].as_ref().is_some_and(|s| s.owns(&ticket)) {
                                states[idx] = Some(HistoryLoadState::Ready);
                            }
                            assert!(slot.release(&token));
                        }
                    }
                    Step::FinishError | Step::FailMissingDirBound => {
                        if let Some((idx, ticket, token)) = active.take() {
                            let owned = states[idx].as_ref().is_some_and(|s| s.owns(&ticket));
                            if owned {
                                states[idx] = Some(HistoryLoadState::RetryAt(now + backoff));
                            }
                            assert!(slot.release(&token));
                            assert_eq!(is_history_load_due(states[idx].as_ref(), now), !owned);
                        }
                    }
                    Step::AdvanceClock => {
                        now += backoff;
                    }
                }
                assert_eq!(slot.is_active(), active.is_some());
                if active.is_some() {
                    assert!(slot.acquire().is_none());
                }
            }
            checked += 1;
            continue;
        }
        for step in STEPS {
            let mut next = trace.clone();
            next.push(step);
            stack.push((depth + 1, next));
        }
    }
    assert_eq!(checked, STEPS.len().pow(4));
}
