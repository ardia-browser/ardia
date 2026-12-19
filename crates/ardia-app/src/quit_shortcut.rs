use ardia_state::Action;
use ardia_state::commands::Command;
use ardia_state::windows::ToastKind;

use crate::coordinator::AppCoordinator;

pub const QUIT_AGAIN_MS: i64 = 2_000;
pub const HINT_PAINT_SLACK_MS: i64 = 250;
pub const SECOND_PRESS_MS: i64 =
    QUIT_AGAIN_MS + ardia_ui::popovers::toast_motion::LEAVE_MS + HINT_PAINT_SLACK_MS;
pub const QUIT_AGAIN_HINT: &str = "Press {keys} again to quit";
pub use ardia_ui::quit_shortcut::{HELD_SHORTCUT_PRESS, SHORTCUT_PRESS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitPress {
    First,
    Again,
}

#[derive(Debug, Default)]
pub struct QuitPresses {
    armed_until: Option<i64>,
}

impl QuitPresses {
    pub fn press(&mut self, now: i64) -> QuitPress {
        if self.armed_until.take().is_some_and(|until| now <= until) {
            return QuitPress::Again;
        }
        self.armed_until = Some(now + SECOND_PRESS_MS);
        QuitPress::First
    }

    pub fn disarm(&mut self) {
        self.armed_until = None;
    }
}

pub fn quit_again_toast(keys: &str, now: i64) -> ardia_state::windows::Toast {
    let message = ardia_ui::i18n::tf(QUIT_AGAIN_HINT, &[("keys", keys)]);
    let mut toast = ardia_ui::popovers::toast::toast(message, ToastKind::Info, None, now);
    toast.expires_at = Some(now + QUIT_AGAIN_MS);
    toast
}

impl AppCoordinator {
    pub fn quit_shortcut_pressed(&self, held: bool) {
        self.quit_shortcut_pressed_at(held, ardia_state::store::now_ms());
    }

    pub(crate) fn quit_shortcut_pressed_at(&self, held: bool, now: i64) {
        if held {
            return;
        }
        let state = self.store().snapshot();
        let hint_in = crate::close_warnings::quit_warning(&state)
            .filter(|_| {
                !self.is_shutting_down()
                    && !self.utility_is_key()
                    && self.downloads_in_progress() == 0
                    && self.quit_attempt.lock().is_none()
            })
            .and_then(|_| crate::approval_notices::notice_window(&state))
            .zip(ardia_ui::keybindings::hint(&state, Command::Quit.id()));
        let Some((window, keys)) = hint_in else {
            self.quit_presses.lock().disarm();
            return self.request_quit_from_user();
        };
        let press = self.quit_presses.lock().press(now);
        match press {
            QuitPress::Again => {
                ardia_telemetry::counts::count("quit_shortcut_second_presses");
                self.request_quit();
            }
            QuitPress::First => {
                let shown = self.dispatch_quietly(Action::PushToast {
                    window,
                    toast: quit_again_toast(&keys, now),
                });
                if shown.is_none() {
                    self.quit_presses.lock().disarm();
                    return self.request_quit_from_user();
                }
                ardia_telemetry::counts::count("quit_shortcut_hints_shown");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_press_inside_the_window_quits_and_a_late_one_asks_again() {
        let mut presses = QuitPresses::default();
        assert_eq!(presses.press(1_000), QuitPress::First);
        assert_eq!(
            presses.press(1_000 + QUIT_AGAIN_MS + ardia_ui::popovers::toast_motion::LEAVE_MS),
            QuitPress::Again,
            "a press while the hint fades out still counts"
        );

        assert_eq!(presses.press(5_000), QuitPress::First);
        assert_eq!(presses.press(5_001 + SECOND_PRESS_MS), QuitPress::First);
        assert_eq!(presses.press(5_002 + SECOND_PRESS_MS), QuitPress::Again);
    }

    #[test]
    fn a_quit_press_after_a_confirmed_or_disarmed_one_starts_over() {
        let mut presses = QuitPresses::default();
        assert_eq!(presses.press(0), QuitPress::First);
        assert_eq!(presses.press(10), QuitPress::Again);
        assert_eq!(presses.press(20), QuitPress::First);
        presses.disarm();
        assert_eq!(presses.press(30), QuitPress::First);
    }

    #[test]
    fn the_hint_names_the_shortcut_and_lasts_as_long_as_a_second_press_counts() {
        let toast = quit_again_toast("⌘Q", 7);
        assert_eq!(toast.message, "Press ⌘Q again to quit");
        assert_eq!(toast.kind, ToastKind::Info);
        assert_eq!(toast.action, None);
        assert_eq!(toast.expires_at, Some(7 + QUIT_AGAIN_MS));
    }
}
