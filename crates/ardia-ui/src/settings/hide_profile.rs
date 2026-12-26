use ardia_state::hidden_profiles::ProfileVisibility;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, prelude::*};

use super::SettingsWindowView;
use super::panes::selected_profile;
use super::profiles::send_all;
use crate::primitives::controls::PushButton;
use crate::primitives::tokens::opacity;

pub fn description(view: &SettingsWindowView) -> Option<String> {
    let profile = selected_profile(view)?;
    let text = if view.state.profile_hidden(&profile) {
        "Hidden from the profile switcher. Its tabs and data are kept."
    } else if !view.state.can_hide_profile(&profile) {
        "You can't hide your only shown profile."
    } else {
        "Hidden profiles stay out of the profile switcher. Their tabs and data are kept."
    };
    Some(text.to_owned())
}

pub fn control(view: &SettingsWindowView) -> AnyElement {
    let Some(profile) = selected_profile(view) else {
        return div().into_any_element();
    };
    let hidden = view.state.profile_hidden(&profile);
    let emit = view.emit.clone();
    div()
        .debug_selector(|| "button:profiles.hideProfile".into())
        .child(
            PushButton::new(
                "button:profiles.hideProfile",
                crate::profiles::menu::hide_title(hidden),
                &view.look.p,
            )
            .disabled(!hidden && !view.state.can_hide_profile(&profile))
            .on_click(move |_, window, cx| {
                send_all(
                    &emit,
                    crate::profiles::menu::hide_msgs(&profile, !hidden),
                    window,
                    cx,
                )
            }),
        )
        .into_any_element()
}

pub fn dim<E: Styled>(pill: E, visibility: &ProfileVisibility, chosen: bool) -> E {
    if visibility.is_hidden() && !chosen {
        pill.opacity(opacity::MUTED)
    } else {
        pill
    }
}
