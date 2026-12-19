use std::sync::mpsc;
use std::time::Instant;

use super::debounce_deadline;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    Changed,
    Quiet,
    Closed,
}

pub(super) trait Changes {
    fn first(&mut self) -> bool;
    fn until(&mut self, deadline: Instant) -> Wait;
    fn now(&self) -> Instant;
}

impl Changes for &mpsc::Receiver<()> {
    fn first(&mut self) -> bool {
        self.recv().is_ok()
    }

    fn until(&mut self, deadline: Instant) -> Wait {
        match self.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(()) => Wait::Changed,
            Err(mpsc::RecvTimeoutError::Timeout) => Wait::Quiet,
            Err(mpsc::RecvTimeoutError::Disconnected) => Wait::Closed,
        }
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

pub(super) fn debounce(mut changes: impl Changes, fire: impl Fn()) {
    while changes.first() {
        let first = changes.now();
        let mut last = first;
        loop {
            match changes.until(debounce_deadline(first, last)) {
                Wait::Changed => last = changes.now(),
                Wait::Quiet => break,
                Wait::Closed => return,
            }
        }
        fire();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::time::Duration;

    use super::*;
    use crate::folder_media::{LONGEST_WAIT, SETTLE};

    struct Scripted {
        clock: Instant,
        changes: VecDeque<Instant>,
    }

    impl Scripted {
        fn at(gaps_ms: &[u64]) -> Scripted {
            let start = Instant::now();
            let mut at = start;
            let changes = gaps_ms
                .iter()
                .map(|gap| {
                    at += Duration::from_millis(*gap);
                    at
                })
                .collect();
            Scripted {
                clock: start,
                changes,
            }
        }
    }

    impl Changes for &mut Scripted {
        fn first(&mut self) -> bool {
            self.changes.pop_front().is_some_and(|at| {
                self.clock = self.clock.max(at);
                true
            })
        }

        fn until(&mut self, deadline: Instant) -> Wait {
            match self.changes.front().copied() {
                Some(at) if at <= deadline => {
                    self.changes.pop_front();
                    self.clock = self.clock.max(at);
                    Wait::Changed
                }
                _ => {
                    self.clock = self.clock.max(deadline);
                    Wait::Quiet
                }
            }
        }

        fn now(&self) -> Instant {
            self.clock
        }
    }

    fn fires(gaps_ms: &[u64]) -> usize {
        let mut script = Scripted::at(gaps_ms);
        let count = Cell::new(0);
        debounce(&mut script, || count.set(count.get() + 1));
        count.get()
    }

    #[test]
    fn a_quick_burst_of_changes_relists_once() {
        assert_eq!(fires(&[0, 15, 15, 15, 15, 15, 15, 15]), 1);
    }

    #[test]
    fn changes_further_apart_than_the_settle_each_relist() {
        let apart = (SETTLE + Duration::from_millis(50)).as_millis() as u64;
        assert_eq!(fires(&[0, apart, apart]), 3);
    }

    #[test]
    fn a_change_inside_the_settle_holds_the_relist_back() {
        let inside = (SETTLE - Duration::from_millis(50)).as_millis() as u64;
        assert_eq!(fires(&[0, inside, inside]), 1);
    }

    #[test]
    fn steady_changes_still_relist_once_per_longest_wait() {
        let step = 100;
        let total = 3 * LONGEST_WAIT.as_millis() as u64;
        let gaps: Vec<u64> = (0..total / step)
            .map(|index| if index == 0 { 0 } else { step })
            .collect();
        assert_eq!(fires(&gaps), 3);
    }

    #[test]
    fn no_changes_never_relist() {
        assert_eq!(fires(&[]), 0);
    }
}
