use ardia_state::TabId;
use gpui::{Context, Window};

use crate::window::browser_window::BrowserWindowView;

impl BrowserWindowView {
    pub(crate) fn menu_blocks_commit_focus(&self) -> bool {
        self.ui.menu.is_some()
            || self.menu_overlay_active
            || crate::window::hover_hold::native_menu_shown_in(self.gpui_window)
            || self.host.native_menu_open()
    }

    pub(crate) fn defer_commit_refocus_or_leave_to_chrome(&mut self, tab: TabId) {
        if self.removed || !self.menu_blocks_commit_focus() {
            ardia_telemetry::counts::count("page_focus_after_commit_left_to_chrome");
        } else if !self.commit_refocus_after_menu.contains(&tab) {
            self.commit_refocus_after_menu.push(tab);
        }
    }

    pub(crate) fn schedule_commit_refocus(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page_keeps_keys_after_commit(&tab, window, cx) {
            self.focus_committed_page(tab, window, cx);
        } else {
            self.defer_commit_refocus_or_leave_to_chrome(tab);
        }
    }

    pub(crate) fn retry_commit_refocus_after_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.removed
            || self.menu_blocks_commit_focus()
            || self.commit_refocus_after_menu.is_empty()
        {
            return;
        }
        let pending = std::mem::take(&mut self.commit_refocus_after_menu);
        for tab in pending {
            self.schedule_commit_refocus(tab, window, cx);
        }
    }

    pub(crate) fn menu_or_prompt_holds_keys(&self) -> bool {
        self.menu_blocks_commit_focus() || self.confirm_close
    }

    pub(crate) fn retry_page_focus_after_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.removed {
            return;
        }
        self.retry_commit_refocus_after_menu(window, cx);
        self.restore_page_focus(window, cx);
    }

    pub(crate) fn refocus_committed_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for tab in self.host.take_pages_to_refocus(&self.window_id) {
            self.schedule_commit_refocus(tab, window, cx);
        }
    }

    pub(crate) fn take_commit_refocus_in_flight(&mut self, tab: &TabId) -> bool {
        let Some(index) = self.commit_refocus_in_flight.iter().position(|t| t == tab) else {
            return false;
        };
        self.commit_refocus_in_flight.swap_remove(index);
        true
    }
}
