use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, Message, msg_send};

use super::{DriverIvars, QuietDriver};
use crate::updater::platform::CHOICE_DISMISS;
use crate::updater::{
    self, Asked, ClickStep, Staged, SwitchEvent, current_channel, note_later, pending_update,
    set_pending,
};

impl QuietDriver {
    pub(crate) fn new(standard: Retained<AnyObject>) -> Retained<QuietDriver> {
        let this = QuietDriver::alloc().set_ivars(DriverIvars {
            standard,
            shown_build: std::cell::RefCell::new(None),
            shown_version: std::cell::RefCell::new(None),
            shown_channel: std::cell::RefCell::new(None),
            check_cancel: std::cell::RefCell::new(None),
            download_cancel: std::cell::RefCell::new(None),
            held_found: std::cell::RefCell::new(None),
            ready_reply: std::cell::RefCell::new(None),
            retry_termination: std::cell::RefCell::new(None),
            superseded: std::cell::Cell::new(false),
            download: std::cell::RefCell::new(crate::updater_progress::DownloadThrottle::default()),
            extract: std::cell::RefCell::new(crate::updater_progress::ExtractThrottle::default()),
            showing_standard: std::cell::Cell::new(false),
            pending_install: crate::update_prewarm::PendingInstall::default(),
        });
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn has_ready_or_retry(&self) -> bool {
        self.ivars().ready_reply.borrow().is_some()
            || self.ivars().retry_termination.borrow().is_some()
    }

    pub(crate) fn retry_termination(&self) -> bool {
        let Some(retry) = self.ivars().retry_termination.borrow_mut().take() else {
            return false;
        };
        let version = self.active_version();
        note_later(SwitchEvent::Installing {
            channel: current_channel(),
            version: (!version.is_empty()).then_some(version),
        });
        updater::settle_now();
        updater::notify_updates();
        retry.call(());
        true
    }

    pub(super) fn hold_found(&self, staged: Staged, user: bool) {
        let asked = match user {
            _ if updater::take_install_when_ready() => Asked::Install,
            true => Asked::Check,
            false => Asked::Background,
        };
        let found = |event: &mut SwitchEvent| matches!(event, SwitchEvent::Found(_));
        updater::NOTED.with(|noted| noted.borrow_mut().pop_if(found));
        let (driver, held) = (self.retain(), staged.clone());
        updater::ask_feed(staged, asked, move |latest| {
            driver.found_answered(held, latest)
        });
    }

    fn found_answered(&self, staged: Staged, latest: Option<String>) {
        let Some((item, state, reply)) = self.ivars().held_found.take() else {
            return;
        };
        let asked = updater::click_at(ClickStep::Reading).unwrap_or(Asked::Background);
        if let Some(latest) = updater::newer_than(&staged.build, latest, asked) {
            updater::move_click(asked, ClickStep::Replacing);
            updater::staging::drop_staged(&staged, Some(latest));
            updater::platform::clear_staged_for_skip(String::new());
            return reply.skip_keeping_skips();
        }
        updater::move_click(asked, ClickStep::Settled);
        updater::set_install_when_ready(asked == Asked::Install);
        note_later(SwitchEvent::Found(staged.shown));
        let _: () = unsafe {
            msg_send![self, showUpdateFoundWithAppcastItem: &*item, state: &*state, reply: &*reply.0]
        };
    }

    pub(crate) fn dismiss_for_channel_switch(&self, next_channel: updater::UpdateChannel) {
        if let Some((_, _, reply)) = self.ivars().held_found.take() {
            reply.call(CHOICE_DISMISS);
        }
        let ready = self.ivars().ready_reply.borrow_mut().take();
        if let Some(ready) = ready {
            if !updater::on_channel(ready.channel.as_deref(), next_channel) {
                self.ivars().superseded.set(true);
                self.ivars().pending_install.reject();
                crate::update_prewarm::reject();
                *self.ivars().retry_termination.borrow_mut() = None;
                updater::platform::clear_staged_for_skip(ready.build);
                ready.reply.skip_keeping_skips();
            } else {
                ready.reply.call(CHOICE_DISMISS);
            }
            return;
        }
        if !self.active_on_channel(next_channel) {
            self.ivars().superseded.set(true);
            self.ivars().pending_install.reject();
            crate::update_prewarm::reject();
            *self.ivars().retry_termination.borrow_mut() = None;
            if pending_update().is_some() {
                set_pending(None);
            }
        }
    }

    pub(super) fn active_channel(&self) -> Option<String> {
        self.ivars()
            .shown_channel
            .borrow()
            .clone()
            .or_else(|| updater::staged().and_then(|staged| staged.channel))
    }

    fn active_on_channel(&self, channel: updater::UpdateChannel) -> bool {
        updater::on_channel(self.active_channel().as_deref(), channel)
    }

    pub(super) fn session_compatible(&self) -> bool {
        !self.ivars().superseded.get() && self.active_on_channel(current_channel())
    }

    pub(crate) fn active_version(&self) -> String {
        self.ivars()
            .shown_version
            .borrow()
            .clone()
            .or_else(|| updater::staged().map(|staged| staged.shown))
            .or_else(|| pending_update().map(|pending| pending.version))
            .unwrap_or_default()
    }
}
