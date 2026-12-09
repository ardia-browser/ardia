use ardia_sync_merge::{Clock, Millis, now_ms};
use std::cell::Cell;

thread_local! {
    static PINNED: Cell<Option<Millis>> = const { Cell::new(None) };
}

pub fn pinned_now() -> Millis {
    PINNED.with(Cell::get).unwrap_or_else(now_ms)
}

#[must_use]
pub struct PinnedNow(Option<Millis>);

impl Drop for PinnedNow {
    fn drop(&mut self) {
        PINNED.with(|cell| cell.set(self.0));
    }
}

pub fn pin_now(now: Millis) -> PinnedNow {
    PinnedNow(PINNED.with(|cell| cell.replace(Some(now))))
}

pub fn clock(device: &str, last: Option<&str>) -> Clock {
    Clock::with_now(device, last, pinned_now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_nests_and_restores() {
        let outer = pin_now(5);
        assert_eq!(pinned_now(), 5);
        {
            let _inner = pin_now(9);
            assert_eq!(pinned_now(), 9);
        }
        assert_eq!(pinned_now(), 5);
        drop(outer);
        assert!(pinned_now() > 5);
    }
}
