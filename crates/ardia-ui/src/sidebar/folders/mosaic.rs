use ardia_theme::layout::sidebar;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};

use super::{MOSAIC_CELL, mosaic_rows};
use crate::scale::px;

pub(crate) fn mosaic<T, G: IntoElement>(
    members: &[T],
    width: f32,
    glyph: impl Fn(&T) -> G,
) -> AnyElement {
    let height = sidebar::pinned_tile_height();
    sized_mosaic(members, width, height, MOSAIC_CELL, glyph)
}

pub(super) fn sized_mosaic<T, G: IntoElement>(
    members: &[T],
    width: f32,
    height: f32,
    cell: f32,
    glyph: impl Fn(&T) -> G,
) -> AnyElement {
    div()
        .w(px(width))
        .h(px(height))
        .flex()
        .flex_col()
        .justify_around()
        .children(mosaic_rows(members).into_iter().map(|row| {
            div()
                .flex()
                .items_center()
                .justify_around()
                .children(row.iter().map(|member| {
                    div()
                        .flex_none()
                        .size(px(cell))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(glyph(member))
                }))
        }))
        .into_any_element()
}
