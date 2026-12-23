use std::cell::{Cell, RefCell};
use std::time::Duration;

use ardia_ui::host::{PendingUpdate, SwitchPhase, UpdateNotice};

use super::{UPDATER, install_when_ready, notify_updates, pending_update, platform};

const UP_TO_DATE_SHOWN_FOR: Duration = Duration::from_secs(5);
const RESTARTING_SHOWN_FOR: Duration = Duration::from_secs(5);

thread_local! {
    static CLOSED: RefCell<Option<Closed>> = const { RefCell::new(None) };
    static RESTARTING: Cell<bool> = const { Cell::new(false) };
    static ROUND: Cell<u32> = const { Cell::new(0) };
    static TIMED_ROUND: Cell<Option<u32>> = const { Cell::new(None) };
}

#[derive(Clone, Debug, PartialEq)]
struct Closed {
    notice: UpdateNotice,
    version: Option<String>,
}

impl Closed {
    fn applied_to(
        closed: Option<&Self>,
        notice: UpdateNotice,
        version: Option<&str>,
    ) -> Option<UpdateNotice> {
        let another_update = |closed: &Self| {
            closed
                .version
                .as_deref()
                .zip(version)
                .is_some_and(|(closed, now)| closed != now)
        };
        notice.after_closing(
            closed
                .filter(|closed| !another_update(closed))
                .map(|closed| closed.notice),
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Facts {
    pub pending: Option<PendingUpdate>,
    pub phase: Option<SwitchPhase>,
    pub asked: bool,
    pub download_failed: bool,
    pub restarts: bool,
}

pub(super) fn notice(facts: &Facts) -> Option<UpdateNotice> {
    let pending = facts
        .pending
        .as_ref()
        .map(|update| UpdateNotice::of_pending(update, facts.restarts));
    if let Some(UpdateNotice::Ready { .. }) = pending {
        return pending;
    }
    let asked = facts.phase.filter(|phase| {
        facts.asked || (*phase == SwitchPhase::Failed && facts.download_failed)
    });
    if let Some(SwitchPhase::Waiting | SwitchPhase::Checking) = asked {
        return Some(UpdateNotice::Checking);
    }
    if pending.is_some() {
        return pending;
    }
    match asked {
        Some(SwitchPhase::Found) => Some(UpdateNotice::Downloading {
            progress: None,
            restarts: facts.restarts,
        }),
        Some(SwitchPhase::UpToDate | SwitchPhase::NewerThanLatest) => Some(UpdateNotice::UpToDate),
        Some(SwitchPhase::Failed) if facts.download_failed => Some(UpdateNotice::DownloadFailed),
        Some(SwitchPhase::Failed) => Some(UpdateNotice::CheckFailed),
        _ => None,
    }
}

fn current() -> Option<UpdateNotice> {
    if RESTARTING.get() {
        return Some(UpdateNotice::Restarting);
    }
    let mut facts = Facts {
        pending: pending_update(),
        restarts: install_when_ready(),
        ..Facts::default()
    };
    UPDATER.with(|cell| {
        if let Ok(cell) = cell.try_borrow()
            && let Some(updater) = cell.as_ref()
        {
            let state = updater.state();
            facts.phase = state.switch_check.as_ref().map(|check| check.phase);
            facts.asked = updater.switch.user_asked();
            facts.download_failed = updater.switch.download_failed();
        }
    });
    notice(&facts)
}

fn current_version() -> Option<String> {
    pending_update().map(|update| update.version).or_else(|| {
        UPDATER.with(|cell| {
            let cell = cell.try_borrow().ok()?;
            cell.as_ref()?.switch.version_outside_pending().map(str::to_owned)
        })
    })
}

pub(crate) fn update_notice() -> Option<UpdateNotice> {
    let notice = current()?;
    let version = current_version();
    CLOSED.with_borrow(|closed| Closed::applied_to(closed.as_ref(), notice, version.as_deref()))
}

pub(super) fn close() {
    let version = current_version();
    CLOSED.set(current().map(|notice| Closed { notice, version }));
    notify_updates();
}

pub(super) fn reopen() {
    CLOSED.set(None);
    ROUND.set(ROUND.get().wrapping_add(1));
}

pub(super) fn note_restart() {
    if !pending_update().is_some_and(|update| update.downloaded) || RESTARTING.replace(true) {
        return;
    }
    notify_updates();
    platform::later(RESTARTING_SHOWN_FOR, || {
        RESTARTING.set(false);
        notify_updates();
    });
}

pub(super) fn time_up_to_date() {
    let round = ROUND.get();
    if update_notice() != Some(UpdateNotice::UpToDate)
        || TIMED_ROUND.replace(Some(round)) == Some(round)
    {
        return;
    }
    platform::later(UP_TO_DATE_SHOWN_FOR, move || {
        if ROUND.get() == round && update_notice() == Some(UpdateNotice::UpToDate) {
            close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(phase: SwitchPhase) -> Facts {
        Facts {
            phase: Some(phase),
            asked: true,
            ..Facts::default()
        }
    }

    #[test]
    fn a_check_nobody_asked_for_stays_silent() {
        for phase in [
            SwitchPhase::Checking,
            SwitchPhase::UpToDate,
            SwitchPhase::Failed,
        ] {
            assert!(notice(&asked(phase)).is_some());
            let quiet = Facts {
                asked: false,
                ..asked(phase)
            };
            assert_eq!(notice(&quiet), None);
        }
    }

    #[test]
    fn checking_again_never_takes_away_a_ready_restart() {
        let again = Facts {
            pending: Some(PendingUpdate::ready("0.2.53")),
            ..asked(SwitchPhase::Checking)
        };
        assert_eq!(notice(&again), Some(UpdateNotice::Ready { closed: false }));
        let downloading = Facts {
            pending: Some(PendingUpdate::downloading("0.2.53", 1, Some(2))),
            ..again
        };
        assert_eq!(notice(&downloading), Some(UpdateNotice::Checking));
    }

    #[test]
    fn a_failed_download_reads_differently_from_a_failed_check() {
        let failed = asked(SwitchPhase::Failed);
        assert_eq!(notice(&failed), Some(UpdateNotice::CheckFailed));
        let download = Facts {
            download_failed: true,
            ..failed
        };
        assert_eq!(notice(&download), Some(UpdateNotice::DownloadFailed));
        let automatic = Facts {
            asked: false,
            ..download
        };
        assert_eq!(notice(&automatic), Some(UpdateNotice::DownloadFailed));
    }

    #[test]
    fn closing_one_update_leaves_the_next_one_open() {
        let ready = UpdateNotice::Ready { closed: false };
        let closed = Closed {
            notice: ready,
            version: Some("0.2.53".into()),
        };
        let shown = |version| Closed::applied_to(Some(&closed), ready, version);
        assert_eq!(
            shown(Some("0.2.53")),
            Some(UpdateNotice::Ready { closed: true })
        );
        assert_eq!(shown(Some("0.2.54")), Some(ready));

        let failed = Closed {
            notice: UpdateNotice::DownloadFailed,
            version: Some("0.2.53".into()),
        };
        let half = UpdateNotice::Downloading {
            progress: Some(0.5),
            restarts: false,
        };
        let shown = |version| Closed::applied_to(Some(&failed), half, version);
        assert_eq!(shown(Some("0.2.53")), None);
        assert_eq!(shown(Some("0.2.54")), Some(half));
    }

    #[test]
    fn closing_the_progress_keeps_it_away_until_the_restart_is_ready() {
        let half = UpdateNotice::Downloading {
            progress: Some(0.5),
            restarts: false,
        };
        let ready = UpdateNotice::Ready { closed: false };
        let preparing = UpdateNotice::Preparing { restarts: false };
        assert_eq!(preparing.after_closing(Some(half)), None);
        assert_eq!(
            UpdateNotice::DownloadFailed.after_closing(Some(half)),
            None
        );
        assert_eq!(ready.after_closing(Some(half)), Some(ready));
        assert_eq!(
            ready.after_closing(Some(ready)),
            Some(UpdateNotice::Ready { closed: true })
        );
    }
}
