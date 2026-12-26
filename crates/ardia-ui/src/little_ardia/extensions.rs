use super::small_chrome::{
    SMALL_BAR_BUTTON, SMALL_BAR_GAP, SMALL_FIELD_GAP, SMALL_FIELD_HEIGHT, buttons_width,
};
use super::{
    BAR_BUTTONS, KeepOnTopButton, LittleArdiaWindowView, field_left, profile_button_shown,
};
use crate::content::toolbar::{FIELD_MIN_WIDTH, LittleExtensions};
use crate::window::chrome::Chrome;
use ardia_theme::layout::LITTLE_ARDIA_BAR_HEIGHT;
use std::sync::Arc;

impl LittleArdiaWindowView {
    fn popup_blocked(&self) -> bool {
        self.menu_holds_keys()
            || self.panel.is_open()
            || self.prompts_drawn
            || self.install_on_screen.is_some()
    }

    /// Transfer normal OS focus only. Never inspect or forward typed characters.
    pub(super) fn focus_visible_extension_popup(
        &mut self,
        popup: Option<&crate::host_data::ExtensionPopupView>,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let slot = ardia_state::TabId::new(crate::popovers::extensions::POPUP_SLOT);
        let Some(popup) = popup else {
            if let Some((_, keys)) = self.popup_key_target.take()
                && keys.is_focused(window)
                && window.is_window_active()
                && !self.popup_blocked()
            {
                self.refocus_page(window, cx);
            }
            return;
        };
        let Some(view) = popup
            .view
            .filter(|v| popup.sized && self.popup_natives.shows_page(&slot, Some(*v)))
        else {
            return;
        };
        if self
            .popup_key_target
            .as_ref()
            .is_some_and(|(old, _)| *old == view)
        {
            return;
        }
        let Some(keys) = self.popup_natives.focus_handle(&slot, cx) else {
            return;
        };
        let prior = self.popup_key_target.replace((view, keys.clone()));
        let can_take = window.focused(cx).is_none_or(|f| f == self.focus)
            || self.natives.holds_focus(window, cx)
            || prior.is_some_and(|(_, k)| k.is_focused(window));
        if !window.is_window_active() || self.popup_blocked() || !can_take {
            return;
        }
        window.focus(&keys, cx);
        let browser = cx.weak_entity();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| {
                let _ = browser.read_with(cx, |this, cx| {
                    let shown = this
                        .host
                        .extension_popup(&this.window_id)
                        .is_some_and(|p| p.sized && p.view == Some(view));
                    if shown
                        && window.is_window_active()
                        && !this.popup_blocked()
                        && this.host.extension_install(&this.window_id).is_none()
                        && keys.is_focused(window)
                    {
                        #[cfg(target_os = "windows")]
                        window.restore_visible_native_input(&keys, cx);
                        this.host.extension_command(
                            crate::host::ExtensionCommand::FocusExtensionView(
                                this.window_id.clone(),
                                view.token(),
                            ),
                        );
                    }
                });
            });
            window.request_redraw();
        });
        window.request_redraw();
    }

    pub(super) fn close_extension_popup(&self) -> bool {
        crate::window::overlay_layers::close_extension_popup(self.host.as_ref(), &self.window_id)
    }
}

pub(super) fn bar_profile(c: &Chrome) -> Option<Arc<ardia_state::profiles::Profile>> {
    profile_button_shown(c.state, c.window)
        .then(|| c.state.profile(c.window.profile_id.as_str()).cloned())
        .flatten()
}

pub(super) fn field_trailing(c: &Chrome) -> (f32, Option<LittleExtensions>) {
    let count = BAR_BUTTONS
        + usize::from(c.ui.keep_on_top != KeepOnTopButton::Hidden)
        + usize::from(bar_profile(c).is_some());
    let right = super::trailing_tools_inset(c) + buttons_width(count) + SMALL_FIELD_GAP;
    let available = c.layout.width - field_left(c.layout.window_frame) - right - SMALL_BAR_GAP;
    let room = (available - FIELD_MIN_WIDTH).max(available.min(SMALL_BAR_BUTTON));
    let extensions = LittleExtensions::new(c, room);
    let extra = extensions
        .as_ref()
        .map_or(0., |row| row.width() + SMALL_BAR_GAP);
    (right + extra, extensions)
}

pub fn field_anchor(c: &Chrome) -> crate::omnibox::frame::UrlAnchor {
    crate::omnibox::frame::UrlAnchor {
        left: field_left(c.layout.window_frame),
        top: (LITTLE_ARDIA_BAR_HEIGHT - SMALL_FIELD_HEIGHT) / 2.0,
        width: (c.layout.width - field_left(c.layout.window_frame) - field_trailing(c).0).max(0.0),
    }
}
