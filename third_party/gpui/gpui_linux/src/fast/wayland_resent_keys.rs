type KeyTime = (u32, u32);

const NO_CLOCK: u32 = 0;

#[derive(Default)]
pub(crate) struct ResentKeys {
    released: Option<KeyTime>,
}

impl ResentKeys {
    pub(crate) fn repeats(&mut self, key: u32, time: u32, pressed: bool) -> bool {
        let released = self.released.take();
        if !pressed {
            self.released = Some((key, time));
        }
        pressed && time != NO_CLOCK && released == Some((key, time))
    }
}

#[cfg(test)]
mod tests {
    use super::ResentKeys;

    const DELETE: u32 = 111;
    const LEFT: u32 = 105;

    fn repeats(events: &[(u32, u32, bool)]) -> Vec<bool> {
        let mut keys = ResentKeys::default();
        let told = |&(key, time, pressed): &_| keys.repeats(key, time, pressed);
        events.iter().map(told).collect()
    }

    #[test]
    fn an_input_method_repeats_a_key_as_a_release_and_a_press_with_one_time() {
        let held = [
            (DELETE, 700, true),
            (DELETE, 700, false),
            (DELETE, 700, true),
            (DELETE, 700, false),
            (DELETE, 700, true),
            (DELETE, 2100, false),
            (DELETE, 2400, true),
        ];
        assert_eq!(
            repeats(&held),
            [false, false, true, false, true, false, false]
        );
    }

    #[test]
    fn another_key_or_another_time_is_a_new_press() {
        assert_eq!(
            repeats(&[(DELETE, 9, false), (LEFT, 9, true), (DELETE, 9, true)]),
            [false; 3]
        );
        assert_eq!(
            repeats(&[(DELETE, 9, false), (DELETE, 10, true)]),
            [false; 2]
        );
    }

    #[test]
    fn a_virtual_keyboard_without_a_clock_only_makes_new_presses() {
        let taps = [(DELETE, 0, true), (DELETE, 0, false), (DELETE, 0, true)];
        assert_eq!(repeats(&taps), [false; 3]);
    }
}
