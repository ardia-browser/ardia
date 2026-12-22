use ardia_theme::tokens::radius;
use gpui::{
    AnyElement, App, IntoElement, MouseButton, ParentElement, Styled, Window, div, prelude::*,
};

use super::{
    BUTTON, INSET, PANEL_PAD, PersonalizeCorner, PersonalizeUi, background, tab_position,
    theme_editor,
};
use crate::primitives::controls::PushButton;
use crate::primitives::icons::Icon;
use crate::primitives::tokens::space;
use crate::scale::px;

const PANEL_GAP_ABOVE_BUTTON: f32 = space::M;

fn background_entry(corner: &PersonalizeCorner, ui: gpui::Entity<PersonalizeUi>) -> AnyElement {
    let p = &corner.p;
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(crate::primitives::tokens::type_size::small()))
                .text_color(p.text_secondary)
                .child(crate::i18n::t("New Tab background")),
        )
        .child(
            PushButton::new("personalize-background", "Background", p)
                .selector("personalize-background")
                .icon(Icon::Photo)
                .on_click(move |_, _, cx| {
                    ui.update(cx, |ui, cx| {
                        ui.background = true;
                        cx.notify();
                    })
                }),
        )
        .into_any_element()
}

pub(super) fn panel(
    corner: &PersonalizeCorner,
    height: gpui::Pixels,
    ui: gpui::Entity<PersonalizeUi>,
    window: &mut Window,
    cx: &mut App,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = &corner.p;
    let focus = ui.read(cx).focus.clone();
    let (id, body) = if ui.read(cx).background
        && let Some(profile) = &corner.profile
    {
        (
            "background-scroll",
            background::body(corner, profile, ui, window, cx).into_any_element(),
        )
    } else {
        let selected = ui.read(cx).selected;
        let entry = corner
            .profile
            .is_some()
            .then(|| background_entry(corner, ui.clone()));
        (
            "personalize-scroll",
            div()
                .flex()
                .flex_col()
                .gap(px(PANEL_PAD))
                .child(theme_editor(corner, selected, ui))
                .child(tab_position(corner))
                .children(entry)
                .into_any_element(),
        )
    };
    let catcher = PushButton::press_target(
        "personalize-catcher",
        "Close Personalize",
        move |_, window, cx| {
            cx.stop_propagation();
            close(window, cx);
        },
    )
    .absolute()
    .inset_0()
    .occlude();
    let sheet = p
        .popover_panel("personalize-panel", radius::card())
        .debug_selector(|| "personalize-panel".into())
        .absolute()
        .right(px(INSET))
        .bottom(px(INSET + BUTTON + PANEL_GAP_ABOVE_BUTTON))
        .w(px(corner.panel_width()))
        .occlude()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !window.default_prevented() && focus.contains_focused(window, cx) {
                window.focus(&focus, cx);
            }
            cx.stop_propagation();
        })
        .child(
            div()
                .id(id)
                .max_h(height - px(INSET * 2. + BUTTON + PANEL_GAP_ABOVE_BUTTON))
                .overflow_y_scroll()
                .child(div().p(px(PANEL_PAD)).child(body)),
        );
    div()
        .absolute()
        .inset_0()
        .child(catcher)
        .child(sheet)
        .into_any_element()
}
