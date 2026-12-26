use ardia_state::{Action, ProfileId};
use gpui::{AnyElement, ParentElement, Styled, div, prelude::*};

use super::SettingsWindowView;
use super::panes::selected_profile;
use super::profiles::{CHANGE_ANCHOR, anchor_of, icon_picker_msgs, icon_title, measured};
use crate::msg::Msg;
use crate::primitives::controls::PushButton;
use crate::primitives::tokens::space;
use crate::profiles::layer::PeopleMsg;
use crate::scale::px;

pub fn description(view: &SettingsWindowView, profile: &ProfileId) -> Option<String> {
    let found = view.state.profile(profile.as_str())?;
    if found.icon_image.is_some() {
        Some("Image".to_owned())
    } else {
        found.icon.as_deref().map(|icon| icon_title(Some(icon)))
    }
}

pub fn icon_control(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let Some(profile) = selected_profile(view) else {
        return div().into_any_element();
    };
    let found = view.state.profile(profile.as_str());
    let has_image = found.is_some_and(|found| found.icon_image.is_some());
    let has_icon = found.is_some_and(|found| found.icon.is_some() || found.icon_image.is_some());
    let remove = has_icon.then(|| {
        let profile = profile.clone();
        let patch = if has_image {
            ardia_state::ProfilePatch {
                icon_image: Some(None),
                ..ardia_state::ProfilePatch::default()
            }
        } else {
            ardia_state::ProfilePatch {
                icon: Some(None),
                ..ardia_state::ProfilePatch::default()
            }
        };
        div().debug_selector(|| "profile-icon-remove".into()).child(
            PushButton::new(
                "profile-icon-remove",
                if has_image { "Remove Image" } else { "Remove" },
                &p,
            )
            .on_click(
                view.emit
                    .click(Msg::Store(Action::UpdateProfile { profile, patch })),
            ),
        )
    });
    let emit = view.emit.clone();
    let change = div()
        .relative()
        .debug_selector(|| "profile-icon-change".into())
        .child(measured(CHANGE_ANCHOR.to_owned()))
        .child(
            PushButton::new(
                "profile-icon-change",
                if has_icon { "Change…" } else { "Add…" },
                &p,
            )
            .on_click(move |_, window, cx| {
                super::profiles::send_all(
                    &emit,
                    icon_picker_msgs(&profile, anchor_of(CHANGE_ANCHOR)),
                    window,
                    cx,
                )
            }),
        );
    div()
        .flex()
        .items_center()
        .gap(px(space::S))
        .children(remove)
        .child(change)
        .into_any_element()
}

pub fn drop_image(
    emit: crate::msg::Emit,
    profile: ProfileId,
) -> impl Fn(&gpui::ExternalPaths, &mut gpui::Window, &mut gpui::App) + 'static {
    move |paths, window, cx| {
        if let Some(path) = paths.paths().first() {
            emit.send(
                Msg::People(PeopleMsg::DropProfileImage {
                    profile: profile.clone(),
                    path: path.clone(),
                }),
                window,
                cx,
            );
        }
    }
}
