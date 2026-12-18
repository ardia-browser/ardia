use gpui::{AnyElement, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::primitives::a11y::Accessible;
use crate::primitives::tokens::{line_height, type_size};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const TILE_INSET: f32 = 6.0;
pub const RADIUS: f32 = 10.0;
pub const BORDER: f32 = 0.5;
pub const LIT_BORDER: f32 = 2.0;
pub const PRESS_SCALE: f32 = crate::library::motion::PRESS_SCALE;
pub const CORNER_INSET: f32 = 4.0;
pub const TEXT_ABOVE: f32 = 6.0;
pub const TEXT_INSET: f32 = 2.0;
pub const FACE_SHARE: f32 = 0.7;
pub const FAVICON: f32 = 32.0;
pub const FILE_ICON: f32 = 48.0;
pub const PROGRESS_INSET: f32 = 6.0;

pub fn radius() -> f32 {
    ardia_theme::theme_look::themed_radius("pinned").unwrap_or(RADIUS)
}

pub fn face_height(tile: f32) -> f32 {
    (tile * FACE_SHARE).round()
}

pub fn text_card_height(tile: f32) -> f32 {
    face_height(tile) + TEXT_ABOVE + line_height::body() + line_height::caption()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardColors {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub stroke: Hsla,
    pub lit: Hsla,
}

pub fn card_colors(p: &crate::look::Palette) -> CardColors {
    let themed = crate::library::panel::item_colors(p);
    CardColors {
        rest: themed.rest.unwrap_or(p.pinned_resting),
        hover: themed.hover,
        pressed: p.tab_pressed,
        stroke: themed.outline.unwrap_or(p.pinned_resting_stroke),
        lit: p.accent,
    }
}

pub struct CardText {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub subtitle_color: Hsla,
    pub muted: bool,
}

pub fn card(
    c: &Chrome,
    id: SharedString,
    label: SharedString,
    (width, face_h): (f32, f32),
    lit: bool,
    face: AnyElement,
    text: Option<CardText>,
) -> gpui::Stateful<gpui::Div> {
    let p = *c.p;
    let colors = card_colors(c.p);
    let group = SharedString::from(format!("{id}:group"));
    div()
        .id(id)
        .debug_selector(|| "library-card".into())
        .a11y_button(label)
        .group(group.clone())
        .relative()
        .flex_none()
        .w(px(width))
        .active(|style| style.scale(PRESS_SCALE))
        .child(
            div()
                .id("library-card-face")
                .relative()
                .w(px(width))
                .h(px(face_h))
                .p(px(TILE_INSET))
                .rounded(px(radius()))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.rest)
                .map(|this| {
                    if lit {
                        this.border(px(LIT_BORDER)).border_color(colors.lit)
                    } else {
                        this.border(px(BORDER)).border_color(colors.stroke)
                    }
                })
                .group_hover(group.clone(), move |style| style.bg(colors.hover))
                .group_active(group, move |style| style.bg(colors.pressed))
                .child(face),
        )
        .when_some(text, |this, text| {
            this.child(
                div()
                    .pt(px(TEXT_ABOVE))
                    .px(px(TEXT_INSET))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(type_size::body()))
                            .line_height(px(line_height::body()))
                            .text_color(if text.muted { p.text_secondary } else { p.text })
                            .truncate()
                            .child(text.title),
                    )
                    .child(
                        div()
                            .text_size(px(type_size::caption()))
                            .line_height(px(line_height::caption()))
                            .text_color(text.subtitle_color)
                            .truncate()
                            .child(text.subtitle),
                    ),
            )
        })
}

pub fn corner(child: AnyElement, shown: bool, group: SharedString) -> AnyElement {
    div()
        .absolute()
        .top(px(CORNER_INSET))
        .right(px(CORNER_INSET))
        .when(!shown, |this| {
            this.opacity(0.0)
                .group_hover(group, |style| style.opacity(1.0))
        })
        .child(child)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_cards_keep_seven_tenths_for_the_face_and_two_lines_below() {
        assert_eq!(face_height(120.0), 84.0);
        assert_eq!(
            text_card_height(120.0),
            84.0 + 6.0 + line_height::body() + line_height::caption()
        );
        assert_eq!(
            (TILE_INSET, RADIUS, LIT_BORDER, PRESS_SCALE),
            (6.0, 10.0, 2.0, 0.985)
        );
    }
}
