use std::time::{Duration, Instant};

const SENT_TOGETHER: Duration = Duration::from_millis(10);
const SHORTEST_HOLD: Duration = Duration::from_millis(80);
const LONGEST_WAIT_FOR_A_HOLD: Duration = Duration::from_millis(200);

struct Down {
    key: u32,
    held: Duration,
    handled: Instant,
}

struct Release {
    key: u32,
    time: u32,
    held: Duration,
    handled: Instant,
    batch_ended: bool,
}

#[derive(Default)]
pub(crate) struct ResentKeys {
    down: Vec<Down>,
    just_released: Option<Release>,
}

impl ResentKeys {
    pub(crate) fn repeats(
        &mut self,
        key: u32,
        time: u32,
        pressed: bool,
        now: Instant,
        repeat_delay: Duration,
    ) -> bool {
        let release = self.just_released.take();
        let down = self.down.iter().position(|down| down.key == key);
        let down = down.map(|at| self.down.swap_remove(at));
        if !pressed {
            let held = down.map_or(Duration::ZERO, |down| {
                down.held + now.saturating_duration_since(down.handled)
            });
            self.just_released = Some(Release {
                key,
                time,
                held,
                handled: now,
                batch_ended: false,
            });
            return false;
        }
        let resent = release.filter(|release| {
            (release.key, release.time) == (key, time)
                && (!release.batch_ended
                    || now.saturating_duration_since(release.handled) < SENT_TOGETHER)
        });
        let held = resent.map_or(Duration::ZERO, |release| release.held);
        self.down.push(Down {
            key,
            held,
            handled: now,
        });
        held >= (repeat_delay / 2).clamp(SHORTEST_HOLD, LONGEST_WAIT_FOR_A_HOLD)
    }

    pub(crate) fn batch_ended(&mut self) {
        if let Some(release) = &mut self.just_released {
            release.batch_ended = true;
        }
    }

    pub(crate) fn handled(&mut self, now: Instant) {
        if let Some(release) = &mut self.just_released {
            release.handled = now;
        } else if let Some(down) = self.down.last_mut() {
            down.handled = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, ResentKeys};

    const DELETE: u32 = 111;
    const LEFT: u32 = 105;
    const TOGETHER: u64 = 0;
    const TAP: u64 = 60;
    const REPEAT_DELAY: u64 = 600;

    #[derive(Clone, Copy, Debug)]
    struct Step {
        after: u64,
        key: u32,
        time: u32,
        pressed: bool,
        handling: u64,
        ends_batch: bool,
    }

    fn step(after: u64, key: u32, time: u32, pressed: bool) -> Step {
        Step {
            after,
            key,
            time,
            pressed,
            handling: 0,
            ends_batch: true,
        }
    }

    fn down(after: u64) -> Step {
        step(after, DELETE, 700, true)
    }

    fn up(after: u64) -> Step {
        step(after, DELETE, 700, false)
    }

    fn repeats(steps: &[Step]) -> Vec<bool> {
        repeats_with(REPEAT_DELAY, steps)
    }

    fn repeats_with(delay: u64, steps: &[Step]) -> Vec<bool> {
        let mut keys = ResentKeys::default();
        let mut now = Instant::now();
        let told = |step: &Step| {
            now += Duration::from_millis(step.after);
            let repeats = keys.repeats(
                step.key,
                step.time,
                step.pressed,
                now,
                Duration::from_millis(delay),
            );
            now += Duration::from_millis(step.handling);
            keys.handled(now);
            if step.ends_batch {
                keys.batch_ended();
            }
            repeats
        };
        steps.iter().map(told).collect()
    }

    #[test]
    fn an_input_method_repeats_a_held_key_as_a_release_and_a_press_sent_together() {
        let held = [
            down(0),
            up(REPEAT_DELAY),
            down(TOGETHER),
            up(5),
            down(TOGETHER),
            step(20, DELETE, 960, false),
            step(300, DELETE, 1260, true),
        ];
        let expected = [false, false, true, false, true, false, false];
        assert_eq!(repeats(&held), expected);
    }

    #[test]
    fn halves_read_in_one_batch_belong_together_however_late_the_second_is_handled() {
        let read_with_the_press = Step {
            ends_batch: false,
            ..up(REPEAT_DELAY)
        };
        assert!(repeats(&[down(0), read_with_the_press, down(50)])[2]);
        assert!(!repeats(&[down(0), up(REPEAT_DELAY), down(50)])[2]);
        let tap = Step {
            ends_batch: false,
            ..up(TAP)
        };
        assert_eq!(repeats(&[down(0), tap, down(TOGETHER)]), [false; 3]);
    }

    #[test]
    fn a_slow_answer_to_the_release_does_not_split_a_repeat() {
        let slow = Step {
            handling: 400,
            ..up(REPEAT_DELAY)
        };
        assert!(repeats(&[down(0), slow, down(TOGETHER)])[2]);
    }

    #[test]
    fn taps_stay_new_presses_when_the_compositor_gives_them_one_time() {
        let taps = [down(0), up(TAP), down(25), up(TAP), down(25)];
        assert_eq!(repeats(&taps), [false; 5]);
        let instant = [down(0), up(TOGETHER), down(TOGETHER), up(TOGETHER)];
        assert_eq!(repeats(&instant), [false; 4]);
        let read_after_a_slow_answer = [
            Step {
                handling: 400,
                ..down(0)
            },
            up(TOGETHER),
            down(TOGETHER),
        ];
        assert_eq!(repeats(&read_after_a_slow_answer), [false; 3]);
    }

    #[test]
    fn keys_without_a_time_repeat_and_tap_like_the_others() {
        let untimed = |after, pressed| step(after, DELETE, 0, pressed);
        let held = [
            untimed(0, true),
            untimed(REPEAT_DELAY, false),
            untimed(TOGETHER, true),
        ];
        assert_eq!(repeats(&held), [false, false, true]);
        let taps = [
            untimed(0, true),
            untimed(TOGETHER, false),
            untimed(TOGETHER, true),
        ];
        assert_eq!(repeats(&taps), [false; 3]);
    }

    #[test]
    fn a_hold_whose_first_press_took_long_is_recognized_after_a_few_repeats() {
        let slow = Step {
            handling: 400,
            ..down(0)
        };
        let held = [slow, up(150), down(0), up(40), down(0), up(40), down(0)];
        let expected = [false, false, false, false, false, false, true];
        assert_eq!(repeats(&held), expected);
    }

    #[test]
    fn a_tap_that_waited_behind_a_slow_frame_is_no_hold() {
        assert_eq!(repeats(&[down(0), up(190), down(2)]), [false; 3]);
    }

    #[test]
    fn a_hold_is_half_the_repeat_delay_within_bounds() {
        for (delay, shortest) in [(0, 80), (100, 80), (200, 100), (600, 200), (2000, 200)] {
            let hold = |length| repeats_with(delay, &[down(0), up(length), down(TOGETHER)])[2];
            assert!(hold(shortest) && !hold(shortest - 1), "delay {delay}");
        }
    }

    #[test]
    fn a_key_pressed_again_after_a_pause_is_new_however_long_it_was_held() {
        let after = |pause| repeats(&[down(0), up(REPEAT_DELAY), down(pause)])[2];
        assert!(after(9) && !after(10));
    }

    #[test]
    fn another_key_during_a_hold_does_not_end_it() {
        let shift = |after, pressed| step(after, LEFT, 650, pressed);
        let joined = [
            down(0),
            shift(30, true),
            up(REPEAT_DELAY),
            down(TOGETHER),
            shift(15, false),
            up(5),
            down(TOGETHER),
        ];
        let expected = [false, false, false, true, false, false, true];
        assert_eq!(repeats(&joined), expected);
    }

    #[test]
    fn only_a_held_key_resent_at_once_repeats_in_every_order_of_steps() {
        const LENGTH: u32 = 5;
        let mut all = Vec::new();
        for after in [TOGETHER, REPEAT_DELAY] {
            for (key, time) in [(DELETE, 700), (DELETE, 701), (LEFT, 700)] {
                all.extend([true, false].map(|pressed| step(after, key, time, pressed)));
            }
        }
        for plan in 0..all.len().pow(LENGTH) {
            let steps: Vec<Step> = (0..LENGTH)
                .map(|at| all[plan / all.len().pow(at) % all.len()])
                .collect();
            let mut expected = Vec::new();
            for (at, now) in steps.iter().enumerate() {
                let resent = |at: usize| {
                    let (now, before) = (steps[at], at.checked_sub(1).map(|at| steps[at]));
                    let same = |step: Step| (step.key, step.time) == (now.key, now.time);
                    now.pressed
                        && now.after == TOGETHER
                        && before.is_some_and(|step| !step.pressed && same(step))
                };
                let mut held = 0;
                let mut press = at;
                while resent(press) {
                    let release = press - 1;
                    let last = steps[..release]
                        .iter()
                        .rposition(|step| step.key == now.key);
                    let Some(earlier) = last.filter(|&last| steps[last].pressed) else {
                        break;
                    };
                    held += steps[earlier + 1..=release]
                        .iter()
                        .map(|step| step.after)
                        .sum::<u64>();
                    press = earlier;
                }
                expected.push(held >= REPEAT_DELAY);
            }
            assert_eq!(repeats(&steps), expected, "{steps:?}");
        }
    }
}
