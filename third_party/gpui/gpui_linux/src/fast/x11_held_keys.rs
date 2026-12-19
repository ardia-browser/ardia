use std::collections::HashSet;

use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{Keycode, Timestamp};
use x11rb::xcb_ffi::XCBConnection;

const SYNTHETIC_RELEASE_GAP_MS: Timestamp = 20;

#[derive(Default)]
pub(crate) struct HeldKeys {
    down: HashSet<Keycode>,
    repeats_send_releases: bool,
}

impl HeldKeys {
    pub(crate) fn new(xcb: &XCBConnection) -> Self {
        Self {
            down: HashSet::new(),
            repeats_send_releases: !ask_for_repeats_without_releases(xcb),
        }
    }

    pub(crate) fn pressed(&mut self, key: Keycode) -> bool {
        !self.down.insert(key)
    }

    pub(crate) fn released(&mut self, key: Keycode) {
        self.down.remove(&key);
    }

    pub(crate) fn keymap_notified(&mut self, keys_from_8: &[u8; 31]) {
        self.down = (8..=Keycode::MAX)
            .filter(|key| is_down(keys_from_8, *key))
            .collect();
    }

    pub(crate) fn is_repeat_release(
        &self,
        release: (Keycode, Timestamp),
        press: (Keycode, Timestamp),
    ) -> bool {
        self.repeats_send_releases
            && release.0 == press.0
            && press.1.saturating_sub(release.1) <= SYNTHETIC_RELEASE_GAP_MS
    }
}

fn is_down(keys_from_8: &[u8; 31], key: Keycode) -> bool {
    usize::from(key / 8)
        .checked_sub(1)
        .and_then(|byte| keys_from_8.get(byte))
        .is_some_and(|bits| bits & (1 << (key % 8)) != 0)
}

pub(crate) fn hold_release<E>(pending: &mut Option<E>, release: E, events: &mut Vec<E>) {
    if let Some(earlier) = pending.replace(release) {
        events.push(earlier);
    }
}

fn ask_for_repeats_without_releases(xcb: &XCBConnection) -> bool {
    let detectable = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
    let answer = xcb
        .xkb_per_client_flags(
            xkb::ID::USE_CORE_KBD.into(),
            detectable,
            detectable,
            0u32.into(),
            0u32.into(),
            0u32.into(),
        )
        .map_err(anyhow::Error::from)
        .and_then(|cookie| cookie.reply().map_err(anyhow::Error::from));
    match answer {
        Ok(reply) if reply.value.contains(detectable) => true,
        Ok(_) => {
            log::info!("the X server keeps sending a release before each key repeat");
            false
        }
        Err(problem) => {
            log::warn!("asking X11 for detectable key repeat failed: {problem}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HeldKeys, hold_release};

    #[test]
    fn a_press_without_a_release_between_is_a_repeat_however_slow_the_repeat() {
        let mut keys = HeldKeys::default();
        assert!(!keys.pressed(24));
        assert!(keys.pressed(24), "a first repeat after any delay");
        assert!(keys.pressed(24));
        assert!(!keys.pressed(25), "another key is its own press");
        keys.released(24);
        assert!(!keys.pressed(24), "a press after a release is fresh");
    }

    #[test]
    fn the_keymap_sent_with_focus_says_which_keys_are_held() {
        let mut keys = HeldKeys::default();
        assert!(!keys.pressed(24));
        assert!(!keys.pressed(36));
        let mut keymap = [0u8; 31];
        keymap[2] = 1;
        keymap[3] = 1 << 6;
        keys.keymap_notified(&keymap);
        assert!(
            keys.pressed(24),
            "held across a window switch, so its queued repeat is still a repeat"
        );
        assert!(!keys.pressed(36), "released while focus was elsewhere");
        assert!(
            keys.pressed(38),
            "held down in the page before focus came back, so this press is its repeat"
        );
        keys.released(38);
        assert!(!keys.pressed(38), "a press after its release is fresh");
    }

    #[test]
    fn only_a_server_that_sends_repeat_releases_has_its_quick_releases_dropped() {
        let mut keys = HeldKeys::default();
        assert!(!keys.is_repeat_release((24, 100), (24, 110)));
        keys.repeats_send_releases = true;
        assert!(keys.is_repeat_release((24, 100), (24, 110)));
        assert!(!keys.is_repeat_release((24, 100), (24, 121)));
        assert!(!keys.is_repeat_release((24, 100), (25, 101)));
    }

    #[test]
    fn a_release_waiting_for_its_repeat_check_is_kept_when_another_release_follows() {
        let mut pending = None;
        let mut events = Vec::new();
        hold_release(&mut pending, "q up", &mut events);
        hold_release(&mut pending, "shift up", &mut events);
        assert_eq!(events, ["q up"]);
        assert_eq!(pending, Some("shift up"));
    }
}
