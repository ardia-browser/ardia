use ardia_state::{Action, WindowId};
use gpui::Context;

use super::LittleArdiaWindowView;

impl LittleArdiaWindowView {
    pub(super) fn schedule_toasts(&mut self, cx: &mut Context<Self>) {
        let Some(little) = self.state.window(self.window_id.as_str()) else {
            return;
        };
        let toasts = little.chrome.toasts.clone();
        self.toast_timers.schedule(
            &self.state,
            &self.host,
            &self.window_id,
            &toasts,
            &mut self.toast_hold,
            &mut self.toast_stack,
            Self::toast_deadline_reached,
            cx,
        );
    }

    pub(super) fn toast_deadline_reached(
        &mut self,
        window: WindowId,
        id: u64,
        cx: &mut Context<Self>,
    ) {
        self.toast_timers.deadline_reached(
            &self.state,
            &self.host,
            window,
            id,
            &mut self.toast_hold,
            &mut self.toast_stack,
            Self::toast_deadline_reached,
            Self::toast_left,
            cx,
        );
    }

    pub(super) fn toast_left(&mut self, window: WindowId, id: u64, cx: &mut Context<Self>) {
        self.toast_timers.left(
            &self.state,
            &self.host,
            window,
            id,
            &mut self.toast_hold,
            &mut self.toast_stack,
            Self::toast_deadline_reached,
            Self::toast_left,
            cx,
        );
    }

    #[cfg(test)]
    pub(crate) fn toast_leaving_since(&self, id: u64) -> Option<i64> {
        self.toast_stack.leaving_since(id)
    }

    pub(super) fn dismiss_toast(&self, id: u64) {
        self.host.dispatch(Action::DismissToast {
            window: self.window_id.clone(),
            id,
        });
    }
}
