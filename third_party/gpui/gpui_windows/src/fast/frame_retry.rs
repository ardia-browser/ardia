use std::cell::Cell;

const PRESENT_RETRIES: u8 = 3;

#[derive(Default)]
pub(crate) struct FrameRetry(Cell<u8>);

impl FrameRetry {
    pub(crate) fn record(&self, submitted: bool) -> bool {
        self.0.set(if submitted {
            0
        } else {
            self.0.get().saturating_add(1)
        });
        submitted
    }

    pub(crate) fn pending(&self) -> bool {
        (1..=PRESENT_RETRIES).contains(&self.0.get())
    }
}

#[cfg(test)]
mod tests {
    use super::FrameRetry;

    #[test]
    fn only_the_first_three_consecutive_refusals_can_keep_a_window_awake() {
        for outcomes in 0..1u16 << 10 {
            let retry = FrameRetry::default();
            let mut last_success = 0;
            for step in 1..=10 {
                let submitted = outcomes & (1 << (step - 1)) != 0;
                if submitted {
                    last_success = step;
                }
                assert_eq!(retry.record(submitted), submitted);
                assert_eq!(retry.pending(), (1..=3).contains(&(step - last_success)));
            }
        }
        let retry = FrameRetry::default();
        for _ in 0..512 {
            retry.record(false);
        }
        assert!(!retry.pending());
        retry.record(true);
        retry.record(false);
        assert!(retry.pending());
    }
}
