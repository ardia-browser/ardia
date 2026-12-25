use ardia_theme::tokens::{concentric, radius};
use gpui::{Entity, Hsla, MouseButton, div, prelude::*, px};

use super::{TextInput, focus_input};
use crate::primitives::controls::field_metrics;
use crate::primitives::tokens::{line_height, space};

pub(crate) fn plugin_field_box(
    input: &Entity<TextInput>,
    multiline: bool,
    border: Hsla,
) -> gpui::Div {
    let target = input.clone();
    div()
        .flex()
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !target.read(cx).is_focused(window) {
                focus_input(&target, window, cx);
                window.prevent_default();
            }
        })
        .when(!multiline, |field| {
            field.items_center().h(px(field_metrics::TEXT_HEIGHT))
        })
        .when(multiline, |field| {
            field
                .items_start()
                .py(px(space::S))
                .line_height(px(line_height::PROSE_BODY))
        })
        .px(px(space::M))
        .rounded(px(concentric(radius::field(), space::XXS)))
        .border_1()
        .border_color(border)
}
