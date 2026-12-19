use std::{sync::Arc, time::Instant};

pub(crate) enum HistoryLoadState {
    Pending(Arc<()>),
    Ready,
    RetryAt(Instant),
}

impl HistoryLoadState {
    pub(super) fn owns(&self, ticket: &Arc<()>) -> bool {
        matches!(self, Self::Pending(current) if Arc::ptr_eq(current, ticket))
    }

    pub(super) fn survives_deletion(&self, owner: bool) -> bool {
        !owner || !matches!(self, Self::Pending(_))
    }
}

pub(super) fn can_rebase(removed: usize, changed: usize) -> bool {
    removed == 0 && changed != 0
}

#[cfg(any(test, kani))]
fn check(owner: bool, replaced: bool, removed: u8, changed: u8) {
    let original = Arc::new(());
    let mut load = Some(HistoryLoadState::Pending(original.clone()));
    load = load.filter(|state| state.survives_deletion(owner));
    if replaced {
        load = Some(HistoryLoadState::Pending(Arc::new(())));
    }
    let valid = load.is_some_and(|state| state.owns(&original));
    assert_eq!(valid, !owner && !replaced);
    let publish = valid && can_rebase(removed as usize, changed as usize);
    if owner || replaced || removed > 0 || changed == 0 {
        assert!(!publish);
    } else {
        assert!(publish);
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn deletion_during_load() {
    check(kani::any(), kani::any(), kani::any(), kani::any());
}

#[test]
fn all_ticket_transitions() {
    for flags in 0..4 {
        for removed in 0..=3 {
            for changed in 0..=3 {
                check(flags & 1 != 0, flags & 2 != 0, removed, changed);
            }
        }
    }
}
