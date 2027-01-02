use std::sync::{Arc, Weak};
use std::time::Instant;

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

pub(super) fn acquire_query(active: &mut Weak<()>) -> Option<Arc<()>> {
    if active.strong_count() != 0 {
        return None;
    }
    let ticket = Arc::new(());
    *active = Arc::downgrade(&ticket);
    Some(ticket)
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

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn deletion_during_load() {
    check(kani::any(), kani::any(), kani::any(), kani::any());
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

#[cfg(any(test, kani))]
fn check_exclusivity(invalidate: bool, worker_finishes_first: bool) {
    let mut active = Weak::new();
    let query = acquire_query(&mut active).unwrap();
    let mut pending = Some(HistoryLoadState::<u8>::Pending(query.clone()));
    assert!(acquire_query(&mut active).is_none());

    if invalidate {
        pending = None;
    }
    assert!(acquire_query(&mut active).is_none());
    if worker_finishes_first {
        drop(query);
        assert_eq!(active.strong_count() != 0, pending.is_some());
        drop(pending);
    } else {
        drop(pending);
        assert!(acquire_query(&mut active).is_none());
        drop(query);
    }

    let next = acquire_query(&mut active).unwrap();
    assert!(acquire_query(&mut active).is_none());
    drop(next);
    assert!(acquire_query(&mut active).is_some());
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn history_query_exclusivity() {
    check_exclusivity(kani::any(), kani::any());
}

#[test]
fn query_exclusivity_across_invalidation_and_completion() {
    for invalidate in [false, true] {
        for worker_finishes_first in [false, true] {
            check_exclusivity(invalidate, worker_finishes_first);
        }
    }
}
