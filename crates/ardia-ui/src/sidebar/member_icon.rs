use ardia_state::tabs::Tab;
use ardia_theme::FaviconLift;
use gpui::{AnyElement, IntoElement, div, prelude::*};

use crate::look::Look;
use crate::primitives::favicon::Favicon;
use crate::sidebar::dusk_look::lifted_parts;
use crate::sidebar::row_look::{self, RowMarks};
use crate::window::chrome::Chrome;

pub(crate) fn member_icon(c: &Chrome, tab: &Tab, marks: RowMarks, side: f32) -> AnyElement {
    let favicon = c.tile_favicon(tab);
    let lift = row_look::favicon_lift(c.look, &favicon);
    let (chip, icon) = lifted_parts(&lift, &favicon, side, tab, c.p);
    faded(marks, &lift, chip, icon)
}

pub(crate) fn faded_icon(
    look: &Look,
    marks: RowMarks,
    favicon: &Favicon,
    side: f32,
    icon: impl IntoElement,
) -> AnyElement {
    let lift = row_look::favicon_lift(look, favicon);
    faded(marks, &lift, row_look::favicon_chip(&lift, side), icon)
}

fn faded(
    marks: RowMarks,
    lift: &FaviconLift,
    chip: Option<AnyElement>,
    icon: impl IntoElement,
) -> AnyElement {
    div()
        .flex_none()
        .relative()
        .when(marks.icon_dimmed(), |this| {
            this.opacity(marks.icon_opacity(lift))
        })
        .children(chip)
        .child(icon)
        .into_any_element()
}
