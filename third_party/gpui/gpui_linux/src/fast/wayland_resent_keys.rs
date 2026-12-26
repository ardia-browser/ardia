use std::time::{Duration, Instant};

const NO_CLOCK: u32 = 0;
const SENT_TOGETHER: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Release {
    key: u32,
    time: u32,
    arrived: Instant,
}

#[derive(Default)]
pub(crate) struct ResentKeys {
    released: Option<Release>,
}

impl ResentKeys {
    pub(crate) fn repeats(&mut self, key: u32, time: u32, pressed: bool, now: Instant) -> bool {
        let released = self.released.take();
        if !pressed {
            self.released = Some(Release {
                key,
                time,
                arrived: now,
            });
            return false;
        }
        time != NO_CLOCK
            && released.is_some_and(|release| {
                (release.key, release.time) == (key, time)
                    && now.saturating_duration_since(release.arrived) < SENT_TOGETHER
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, ResentKeys};

    const DELETE: u32 = 111;
    const LEFT: u32 = 105;
    const AT_ONCE: u64 = 0;
    const A_QUICK_TAP: u64 = 25;

    fn repeats(events: &[(u64, u32, u32, bool)]) -> Vec<bool> {
        let mut keys = ResentKeys::default();
        let mut now = Instant::now();
        let told = |&(after, key, time, pressed): &_| {
            now += Duration::from_millis(after);
            keys.repeats(key, time, pressed, now)
        };
        events.iter().map(told).collect()
    }

    #[test]
    fn an_input_method_repeats_a_key_as_a_release_and_a_press_sent_together() {
        let held = [
            (0, DELETE, 700, true),
            (600, DELETE, 700, false),
            (AT_ONCE, DELETE, 700, true),
            (40, DELETE, 700, false),
            (AT_ONCE, DELETE, 700, true),
            (40, DELETE, 2100, false),
            (300, DELETE, 2400, true),
        ];
        assert_eq!(
            repeats(&held),
            [false, false, true, false, true, false, false]
        );
    }

    #[test]
    fn a_second_tap_is_a_new_press_when_the_compositor_reuses_one_time() {
        let taps = [
            (0, DELETE, 700, true),
            (60, DELETE, 700, false),
            (A_QUICK_TAP, DELETE, 700, true),
            (60, DELETE, 700, false),
        ];
        assert_eq!(repeats(&taps), [false; 4]);
    }

    #[test]
    fn only_a_release_of_that_key_with_that_time_just_before_makes_a_press_a_repeat() {
        const LENGTH: u32 = 3;
        let mut steps = Vec::new();
        for after in [AT_ONCE, A_QUICK_TAP] {
            for key in [DELETE, LEFT] {
                for time in [0, 700, 701] {
                    steps.extend([true, false].map(|pressed| (after, key, time, pressed)));
                }
            }
        }
        for plan in 0..steps.len().pow(LENGTH) {
            let events: Vec<_> = (0..LENGTH)
                .map(|at| steps[plan / steps.len().pow(at) % steps.len()])
                .collect();
            let expected: Vec<bool> = (0..events.len())
                .map(|at| {
                    let (after, key, time, pressed) = events[at];
                    let before = at.checked_sub(1).map(|before| events[before]);
                    let resent = before.is_some_and(|(_, k, t, p)| (k, t, p) == (key, time, false));
                    pressed && resent && time != 0 && after == AT_ONCE
                })
                .collect();
            assert_eq!(repeats(&events), expected, "{events:?}");
        }
    }
}
