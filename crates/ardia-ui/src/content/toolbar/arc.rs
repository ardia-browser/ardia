use ardia_state::settings::ToolbarLook;
use gpui::{AnyElement, IntoElement, div, prelude::*};

use super::FIELD_TRAILING_INSET;
use crate::scale::px;

pub const ARC_FIELD_MIN_WIDTH: f32 = 240.0;
pub const ARC_GROUP_MIN_WIDTH: f32 = 72.0;

pub fn arc_side(lead: f32, trailing_buttons: usize, field_button: f32) -> f32 {
    lead.max(trailing_buttons as f32 * field_button + FIELD_TRAILING_INSET)
}

pub fn arc_field(look: ToolbarLook, width: f32, side: f32) -> bool {
    look == ToolbarLook::Arc
        && width >= ARC_FIELD_MIN_WIDTH
        && width - 2.0 * side >= ARC_GROUP_MIN_WIDTH
}

pub(super) fn lead_column(side: f32, badges: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(side))
        .h_full()
        .flex()
        .items_center()
        .children(badges)
        .into_any_element()
}

pub(super) fn trailing_column(side: f32, buttons: impl IntoElement) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(side))
        .h_full()
        .pr(px(FIELD_TRAILING_INSET))
        .flex()
        .items_center()
        .justify_end()
        .child(buttons)
        .into_any_element()
}
