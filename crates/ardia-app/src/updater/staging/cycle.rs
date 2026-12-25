use std::time::Duration;

use super::{
    ANSWERING, Asked, ClickStep, DROP_FAILURES, FOLLOW_UP, HURRY_UNTIL, INSTALLING, STAGED_ACTION,
    Staged, StagedAction, ask_feed, click_at, drop_staged, dropping, end_click, forget_staged,
    hurrying_drop, join_click, move_click, newer_than, replacing, staged,
};
use crate::updater::skip::mark_skip_sent;
use crate::updater::{
    BUSY_RETRY_AFTER, FAILURES_DEFAULTS_KEY, PendingUpdate, SWITCH_RETRY_EVERY, SwitchEvent,
    UPDATER, Updater, arm_tick, clear_install_when_ready, clear_install_when_ready_for,
    notify_updates, pending_update, platform, set_install_when_ready, set_install_when_ready_for,
    set_pending, settle_now,
};

impl Updater {
    pub(crate) fn answer_now(&mut self) -> bool {
        let Some(sparkle) = &self.sparkle else {
            return false;
        };
        let Some(action) = STAGED_ACTION.with(|action| action.borrow().clone()) else {
            return false;
        };
        if ANSWERING.with(|answering| answering.borrow().is_some())
            || sparkle.session_in_progress()
            || !sparkle.can_check()
        {
            return false;
        }
        ANSWERING.with(|answering| *answering.borrow_mut() = Some(action));
        sparkle.check_in_background();
        true
    }

    pub(crate) fn cycle_finished(&mut self, failed: bool, session: Option<u64>) {
        clear_install_when_ready_for(session);
        if click_at(ClickStep::Settled).is_some() {
            end_click();
        }
        if !failed {
            DROP_FAILURES.with(|failures| failures.set(0));
            HURRY_UNTIL.with(|until| until.set(None));
        }
        if let Some((build, action)) = ANSWERING.with(|answering| answering.borrow_mut().take())
            && STAGED_ACTION.with(|slot| slot.borrow().as_ref() == Some(&(build.clone(), action)))
        {
            if action == StagedAction::Drop && failed {
                let shift = DROP_FAILURES.with(|failures| {
                    let count = failures.get();
                    failures.set(count.saturating_add(1));
                    count.min(8)
                });
                let cap = if hurrying_drop() {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(60)
                };
                let retry_after =
                    Duration::from_millis(250u64.saturating_mul(1u64 << shift)).min(cap);
                log::warn!(
                    "[updater] the cycle to drop build {build} failed before Sparkle asked; retrying in {} ms",
                    retry_after.as_millis()
                );
                arm_tick(retry_after);
                if replacing() {
                    end_click();
                    set_pending(None);
                    self.switch
                        .handle(SwitchEvent::ManualStarted(self.channel()));
                }
            } else {
                DROP_FAILURES.with(|failures| failures.set(0));
                HURRY_UNTIL.with(|until| until.set(None));
                log::info!(
                    "[updater] the installer for build {build} was gone before it could be asked to {}",
                    if action == StagedAction::Drop {
                        "stop"
                    } else {
                        "install"
                    }
                );
                STAGED_ACTION.with(|slot| *slot.borrow_mut() = None);
                forget_staged(&build);
                if action == StagedAction::Drop {
                    mark_skip_sent(build);
                }
                self.force_next = true;
                arm_tick(Duration::from_secs(1));
            }
        }
        if let Some(build) = INSTALLING.with(|installing| installing.borrow_mut().take())
            && failed
        {
            log::warn!("[updater] installing build {build} failed");
            forget_staged(&build);
            if !self.can_offer_restart() {
                if pending_update().is_some_and(|pending| pending.downloaded) {
                    set_pending(None);
                }
                self.switch.handle(SwitchEvent::RetireReady);
            }
            self.force_next = true;
            arm_tick(Duration::from_secs(1));
        }
        if FOLLOW_UP.with(|follow| follow.replace(false)) || replacing() {
            self.force_next = true;
            arm_tick(Duration::from_secs(1));
        }
        if self.scheduled_check.take().is_none() {
            return;
        }
        let failures = if failed {
            ardia_telemetry::counts::count("update_checks_scheduled_failed");
            Self::failures().saturating_add(1)
        } else {
            0
        };
        platform::set_default_string(FAILURES_DEFAULTS_KEY, &failures.to_string());
        arm_tick(Duration::from_secs(1));
    }

    pub fn install_now(&mut self) {
        if self
            .sparkle
            .as_ref()
            .is_some_and(platform::Sparkle::retry_termination)
        {
            ardia_telemetry::counts::count("update_button_clicks");
            return;
        }
        let Some(pending) = pending_update() else {
            return;
        };
        ardia_telemetry::counts::count("update_button_clicks");
        if pending.in_progress() {
            let session = self
                .sparkle
                .as_ref()
                .and_then(platform::Sparkle::current_session);
            set_install_when_ready_for(session);
            log::info!("[updater] will install {} once ready", pending.version);
            notify_updates();
            return;
        }
        if !self.feed_first(Asked::Install) {
            self.install_pending(pending);
        }
    }

    pub(crate) fn feed_first(&mut self, asked: Asked) -> bool {
        if join_click(asked) {
            return true;
        }
        let sparkle = self.sparkle.as_ref();
        let ready = sparkle.and_then(platform::Sparkle::ready_build);
        let idle = INSTALLING.with(|build| build.borrow().is_none());
        let held = ready
            .or_else(staged)
            .filter(|held| idle && !dropping(&held.build));
        let Some(held) = held else {
            return false;
        };
        let answer = held.clone();
        ask_feed(held, asked, move |latest| click_answered(answer, latest));
        true
    }

    fn answer_click(&mut self, held: &Staged, latest: Option<String>) {
        let Some(asked) = click_at(ClickStep::Reading) else {
            return;
        };
        end_click();
        if let Some(latest) = newer_than(&held.build, latest, asked) {
            move_click(asked, ClickStep::Replacing);
            if let Some(sparkle) = &self.sparkle {
                sparkle.dismiss_ready_for_channel_switch(self.channel());
            }
            drop_staged(held, Some(latest));
            self.answer_now();
        } else if asked != Asked::Install {
            self.check_sparkle();
        } else if let Some(pending) = pending_update() {
            self.install_pending(pending);
        }
    }

    pub(crate) fn check_again(&mut self) -> Duration {
        let sparkle = self.sparkle.as_ref();
        if sparkle.is_some_and(|sparkle| sparkle.session_in_progress() || !sparkle.can_check()) {
            return SWITCH_RETRY_EVERY;
        }
        let asked = click_at(ClickStep::Replacing).unwrap_or(Asked::Background);
        move_click(asked, ClickStep::Settled);
        if let Some(pending) = pending_update() {
            set_pending(Some(PendingUpdate::available(pending.version)));
        }
        set_install_when_ready(asked == Asked::Install);
        if asked != Asked::Background {
            self.switch
                .handle(SwitchEvent::ManualStarted(self.channel()));
            notify_updates();
        }
        match sparkle {
            Some(sparkle) if asked == Asked::Background => sparkle.check_in_background(),
            Some(sparkle) => sparkle.check(),
            None => {}
        }
        BUSY_RETRY_AFTER
    }

    fn install_pending(&mut self, pending: PendingUpdate) {
        if self.sparkle.is_none() {
            return log::info!(
                "[updater] install of {} asked, with no updater here",
                pending.version
            );
        }
        if pending.downloaded {
            clear_install_when_ready();
        } else {
            let session = self
                .sparkle
                .as_ref()
                .and_then(platform::Sparkle::current_session);
            set_install_when_ready_for(session);
        }
        if self
            .sparkle
            .as_ref()
            .is_some_and(platform::Sparkle::install)
        {
            return;
        }
        match staged().filter(|_| pending.downloaded) {
            Some(staged) if dropping(&staged.build) => {}
            Some(staged) => {
                STAGED_ACTION.with(|action| {
                    *action.borrow_mut() = Some((staged.build, StagedAction::Install))
                });
                if !self.answer_now() {
                    arm_tick(Duration::from_secs(1));
                }
            }
            None => {
                if let Some(sparkle) = &self.sparkle {
                    if sparkle.can_check() {
                        self.switch
                            .handle(SwitchEvent::ManualStarted(self.channel()));
                        notify_updates();
                    }
                    sparkle.check();
                }
            }
        }
    }
}

fn click_answered(held: Staged, latest: Option<String>) {
    UPDATER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut cell) => {
            if let Some(updater) = cell.as_mut() {
                updater.answer_click(&held, latest);
            }
        }
        Err(_) => platform::later(SWITCH_RETRY_EVERY, move || click_answered(held, latest)),
    });
    settle_now();
    notify_updates();
}
