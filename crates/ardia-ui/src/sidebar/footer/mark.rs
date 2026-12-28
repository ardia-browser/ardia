use ardia_state::profiles::Profile;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};

use super::{SWITCHER_ICON, SWITCHER_ICON_CELL, SWITCHER_ICON_CELL_MIN};
use crate::scale::px;

pub fn mark(
    host: &dyn crate::host::UiHost,
    profile: &Profile,
    icon: Option<&str>,
    cell: f32,
    color: gpui::Hsla,
    opacity: f32,
) -> AnyElement {
    if icon.is_some()
        && let Some(image) = profile.icon_image.as_deref().and_then(|payload| {
            crate::profiles::icon_image::badge_image(payload, cell.min(SWITCHER_ICON_CELL))
        })
    {
        return div().opacity(opacity).child(image).into_any_element();
    }
    if let Some(name) = crate::icon_picker::symbols::icon_symbol(icon) {
        return div()
            .opacity(opacity)
            .child(crate::icon_picker::symbols::symbol(
                host,
                name,
                SWITCHER_ICON,
                SWITCHER_ICON_CELL_MIN,
                crate::icon_picker::symbols::SymbolWeight::Semibold,
                color,
            ))
            .into_any_element();
    }
    match icon {
        Some(text) => div()
            .w(px(cell.min(SWITCHER_ICON_CELL)))
            .flex()
            .justify_center()
            .text_size(px(SWITCHER_ICON))
            .line_height(px(SWITCHER_ICON_CELL))
            .text_color(color)
            .opacity(opacity)
            .child(SharedString::from(text.to_owned()))
            .into_any_element(),
        None => div()
            .size(px(super::dot_size(cell)))
            .rounded_full()
            .bg(color.opacity(opacity))
            .into_any_element(),
    }
}

pub fn drop_image(
    emit: crate::msg::Emit,
    profile: ardia_state::ProfileId,
) -> impl Fn(&gpui::ExternalPaths, &mut gpui::Window, &mut gpui::App) {
    move |paths, window, cx| {
        if let Some(path) = paths.paths().first() {
            emit.send(
                crate::msg::Msg::People(crate::profiles::layer::PeopleMsg::DropProfileImage {
                    profile: profile.clone(),
                    path: path.clone(),
                }),
                window,
                cx,
            );
        }
    }
}
