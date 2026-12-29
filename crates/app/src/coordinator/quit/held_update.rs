use super::AppCoordinator;

pub(crate) type UntoldNotice = Option<(Option<ui::host::PendingUpdate>, String)>;

impl AppCoordinator {
    pub(crate) fn tell_update_notice(&self, message: String) {
        if !self.show_update_notice(message.clone()) {
            log::info!("[updater] the failed update is told in the next browser window");
            *self.untold_update_notice.lock() = Some((crate::updater::pending_update(), message));
        }
    }

    pub(crate) fn release_window_notices(&self) {
        self.release_approval_notices();
        let untold = self.untold_update_notice.lock().take();
        if let Some((offered, message)) = untold
            && offered == crate::updater::pending_update()
        {
            self.tell_update_notice(message);
        }
    }

    pub(crate) fn drop_held_update_off_channel(&self, channel: ui::host::UpdateChannel) {
        self.drop_held_update_if(
            |_, held| held.channel() != channel,
            "the update channel changed",
        );
    }

    pub(crate) fn show_update_notice(&self, message: String) -> bool {
        const NOTICE_MS_PER_CHARACTER: i64 = 60;
        const SHORTEST_NOTICE_MS: i64 = 10_000;
        let state = self.store().snapshot();
        let Some(window) = crate::approval_notices::notice_window(&state) else {
            return false;
        };
        let now = state::store::now_ms();
        let reading_time = message.chars().count() as i64 * NOTICE_MS_PER_CHARACTER;
        self.dispatch_quietly(state::Action::PushToast {
            window,
            toast: state::windows::Toast {
                id: ui::popovers::toast::next_toast_id(),
                kind: state::windows::ToastKind::Error,
                message,
                action: None,
                icon: None,
                created_at: now,
                expires_at: Some(now + reading_time.max(SHORTEST_NOTICE_MS)),
            },
        });
        true
    }
}
