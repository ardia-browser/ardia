use std::cell::RefCell;

use ardia_state::windows::ToastKind;
use ardia_state::{Action, WindowId};
use ardia_ui::host::{SwitchPhase, UpdaterState};
use ardia_ui::popovers::toast;

use crate::coordinator::AppCoordinator;

enum MenuCheck {
    Idle,
    Requested,
    Checking(WindowId, u64),
}

thread_local! {
    static REQUEST: RefCell<MenuCheck> = const { RefCell::new(MenuCheck::Idle) };
}

pub(super) fn asked_from_menu(coordinator: &AppCoordinator) {
    REQUEST.with_borrow_mut(|request| {
        if matches!(request, MenuCheck::Idle) {
            *request = MenuCheck::Requested;
        }
    });
    answer(coordinator);
}

pub(super) fn answer(coordinator: &AppCoordinator) {
    if REQUEST.with_borrow(|request| matches!(request, MenuCheck::Idle)) {
        return;
    }
    let state = super::UPDATER.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|updater| updater.as_ref().map(super::Updater::state))
    });
    let Some(state) = state else {
        return;
    };
    let action = REQUEST.with_borrow_mut(|request| {
        request.advance(
            &state,
            || coordinator.focused_window(),
            ardia_state::store::now_ms(),
        )
    });
    if let Some(action) = action {
        if let Action::PushToast { .. } = &action
            && let Some(report) = &state.switch_check
        {
            ardia_telemetry::counts::count(match report.phase {
                SwitchPhase::Waiting | SwitchPhase::Checking => "update_menu_check_started",
                SwitchPhase::UpToDate | SwitchPhase::NewerThanLatest => {
                    "update_menu_check_up_to_date"
                }
                SwitchPhase::Failed => "update_menu_check_failed",
                _ => "update_menu_check_found",
            });
        }
        coordinator.dispatch_quietly(action);
    }
}

impl MenuCheck {
    fn advance(
        &mut self,
        state: &UpdaterState,
        focused: impl FnOnce() -> Option<WindowId>,
        now: i64,
    ) -> Option<Action> {
        let Some(report) = &state.switch_check else {
            return match std::mem::replace(self, Self::Idle) {
                Self::Checking(window, id) => Some(Action::DismissToast { window, id }),
                _ => None,
            };
        };
        let progress = matches!(report.phase, SwitchPhase::Waiting | SwitchPhase::Checking);
        let window = match self {
            Self::Idle => return None,
            Self::Requested => focused()?,
            Self::Checking(..) if progress => return None,
            Self::Checking(window, _) => window.clone(),
        };
        let line = ardia_ui::settings::updates::switch_check_line(
            Some(state),
            ardia_ui::settings::updates::APP,
        )?;
        let mut toast = match report.phase {
            SwitchPhase::Waiting | SwitchPhase::Checking => toast::checking(line, now),
            SwitchPhase::UpToDate | SwitchPhase::NewerThanLatest => toast::copied(line, now),
            SwitchPhase::Failed => toast::toast(
                "Couldn't check for updates. Try again in a moment.",
                ToastKind::Error,
                None,
                now,
            ),
            _ => toast::toast(line, ToastKind::Info, None, now),
        };
        if let Self::Checking(_, id) = self {
            toast.id = *id;
        }
        *self = if progress {
            Self::Checking(window.clone(), toast.id)
        } else {
            Self::Idle
        };
        Some(Action::PushToast { window, toast })
    }
}

#[cfg(test)]
mod tests {
    use ardia_ui::host::{UpdateChannel, UpdaterReport};

    use super::*;

    fn state(phase: SwitchPhase, version: Option<&str>) -> UpdaterState {
        UpdaterState {
            configured: true,
            automatic_checks: true,
            automatic_downloads: true,
            can_check: true,
            session_in_progress: false,
            last_check_ms: None,
            version: "0.2.52-nightly.5".into(),
            display_version: "0.2.52 Nightly 5".into(),
            channel: UpdateChannel::Nightly,
            switch_check: Some(UpdaterReport {
                phase,
                channel: UpdateChannel::Nightly,
                version: version.map(str::to_owned),
            }),
        }
    }

    fn show(
        request: &mut MenuCheck,
        state: &UpdaterState,
        now: i64,
    ) -> ardia_state::windows::Toast {
        let Action::PushToast { window, toast } = request
            .advance(state, || Some(WindowId::new("first")), now)
            .expect("a notice")
        else {
            panic!("expected a toast");
        };
        assert_eq!(window, WindowId::new("first"));
        toast
    }

    #[test]
    fn a_slow_menu_check_settles_in_the_same_window_and_slot() {
        let mut request = MenuCheck::Requested;
        let checking = show(&mut request, &state(SwitchPhase::Checking, None), 0);
        assert_eq!(checking.message, "Checking Nightly…");
        assert_eq!(checking.icon.as_deref(), Some(toast::SPINNER_ICON));
        assert_eq!(checking.expires_at, None);
        let at = toast::TOAST_MS * 2;
        let current = state(SwitchPhase::UpToDate, None);
        let Some(Action::PushToast { window, toast }) =
            request.advance(&current, || Some(WindowId::new("second")), at)
        else {
            panic!("expected a result");
        };
        assert_eq!(window, WindowId::new("first"));
        assert_eq!(toast.id, checking.id);
        assert_eq!(toast.message, "You're up to date on Nightly.");
        assert_eq!(toast.icon.as_deref(), Some(toast::COPIED_ICON));
        assert_eq!(toast.expires_at, Some(at + toast::TOAST_MS));
        assert!(request.advance(&current, || None, at).is_none());
    }

    #[test]
    fn only_current_versions_get_the_checkmark() {
        let current = show(
            &mut MenuCheck::Requested,
            &state(SwitchPhase::NewerThanLatest, None),
            0,
        );
        assert_eq!(current.icon.as_deref(), Some(toast::COPIED_ICON));
        let found = show(
            &mut MenuCheck::Requested,
            &state(SwitchPhase::Found, Some("0.2.53 Nightly 1")),
            0,
        );
        assert_eq!(
            found.message,
            "Ardia 0.2.53 Nightly 1 is available on Nightly."
        );
        assert!(found.icon.is_none());
        let failed = show(
            &mut MenuCheck::Requested,
            &state(SwitchPhase::Failed, None),
            0,
        );
        assert_eq!(failed.kind, ToastKind::Error);
        assert!(failed.icon.is_none());
    }

    #[test]
    fn progress_shows_once_and_is_removed_if_the_check_ends_without_an_answer() {
        let mut request = MenuCheck::Requested;
        let waiting = show(&mut request, &state(SwitchPhase::Waiting, None), 0);
        let mut next = state(SwitchPhase::Checking, None);
        assert!(request.advance(&next, || None, 1).is_none());
        next.switch_check = None;
        assert_eq!(
            request.advance(&next, || None, 2),
            Some(Action::DismissToast {
                window: WindowId::new("first"),
                id: waiting.id,
            })
        );
        assert!(matches!(request, MenuCheck::Idle));
    }
}
