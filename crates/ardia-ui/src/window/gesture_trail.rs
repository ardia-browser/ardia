use gpui::{AnyElement, Hsla, IntoElement, Styled, canvas, point};

use crate::scale::px;

pub const TRAIL_WIDTH: f32 = 4.0;

pub(crate) fn trail(points: Vec<(f32, f32)>, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut points = points.iter();
            let Some((first_x, first_y)) = points.next() else {
                return;
            };
            let mut path = gpui::PathBuilder::stroke(px(TRAIL_WIDTH));
            path.move_to(point(
                bounds.origin.x + px(*first_x),
                bounds.origin.y + px(*first_y),
            ));
            for (x, y) in points {
                path.line_to(point(bounds.origin.x + px(*x), bounds.origin.y + px(*y)));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}
