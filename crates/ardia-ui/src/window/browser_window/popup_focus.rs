use std::sync::Arc;

use ardia_engine::NativeViewHandle;
use ardia_state::TabId;
use gpui::{App, Context, FocusHandle, Focusable as _, Window};

use super::BrowserWindowView;
use crate::host::ExtensionCommand;
use crate::host_data::ExtensionPopupView;

pub(crate) const EXTENSION_POPUP_SLOT: &str = "extension-popup";

#[derive(Default)]
pub(super) struct PopupKeys {
    opened: Option<(NativeViewHandle, Option<String>)>,
    keyed: Option<(NativeViewHandle, FocusHandle)>,
}

impl BrowserWindowView {
    pub(super) fn hand_keys_to_extension_popup(
        &mut self,
        popup: Option<&ExtensionPopupView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = TabId::new(EXTENSION_POPUP_SLOT);
        if let Some(view) = popup.and_then(|popup| popup.view)
            && self
                .popup_keys
                .opened
                .as_ref()
                .is_none_or(|(opened, _)| *opened != view)
        {
            let hero_text = self.panel.is_hero().then(|| self.panel.typed().to_owned());
            self.popup_keys.opened = Some((view, hero_text));
        }
        let shown = popup
            .filter(|popup| popup.sized)
            .and_then(|popup| popup.view)
            .filter(|view| self.popup_natives.shows_page(&slot, Some(*view)));
        if let Some(view) = shown {
            let keyed = self
                .popup_keys
                .keyed
                .as_ref()
                .is_some_and(|(keyed, _)| *keyed == view);
            if !keyed && let Some(keys) = self.popup_natives.focus_handle(&slot, cx) {
                self.popup_keys.keyed = Some((view, keys.clone()));
                if !window.is_window_active() {
                    ardia_telemetry::counts::count("extension_popup_focus_left_inactive");
                } else if self.chrome_free_for_popup(view, window, cx) {
                    window.focus(&keys, cx);
                    ardia_telemetry::counts::count("extension_popups_focused");
                    self.focus_engine_popup(view, keys, window);
                } else {
                    ardia_telemetry::counts::count("extension_popup_focus_left_with_chrome");
                }
            }
            return;
        }
        if popup.is_none() {
            self.popup_keys.opened = None;
            if let Some((_, keys)) = self.popup_keys.keyed.take()
                && self.keys_left_with_closed_popup(&keys, window, cx)
            {
                self.refocus_page(window, cx);
            }
        }
    }

    fn chrome_free_for_popup(&self, view: NativeViewHandle, window: &Window, cx: &App) -> bool {
        !self.hero_typed_since_popup_opened(view, window, cx)
            && self.chrome_free_for_page(window, cx)
    }

    fn hero_typed_since_popup_opened(
        &self,
        view: NativeViewHandle,
        window: &Window,
        cx: &App,
    ) -> bool {
        self.panel.is_hero()
            && self.panel.input.focus_handle(cx).is_focused(window)
            && self
                .popup_keys
                .opened
                .as_ref()
                .is_none_or(|(opened, hero_text)| {
                    *opened != view || hero_text.as_deref() != Some(self.panel.typed())
                })
    }

    fn keys_left_with_closed_popup(&self, popup: &FocusHandle, window: &Window, cx: &App) -> bool {
        popup.is_focused(window)
            || window
                .focused(cx)
                .is_none_or(|focused| focused == self.focus)
    }

    fn focus_engine_popup(&self, view: NativeViewHandle, keys: FocusHandle, window: &mut Window) {
        let host = Arc::clone(&self.host);
        let owner = self.window_id.clone();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                let still_shown = host
                    .extension_popup(&owner)
                    .is_some_and(|popup| popup.sized && popup.view == Some(view));
                if !still_shown {
                    ardia_telemetry::counts::count("extension_popup_focus_dropped_for_replaced");
                } else if !window.is_window_active() {
                    ardia_telemetry::counts::count("extension_popup_focus_dropped_inactive");
                } else if keys.is_focused(window) {
                    host.extension_command(ExtensionCommand::FocusPopup(owner, view.token()));
                } else {
                    ardia_telemetry::counts::count("extension_popup_focus_dropped_for_chrome");
                }
            });
            window.refresh();
        });
        window.refresh();
    }
}
