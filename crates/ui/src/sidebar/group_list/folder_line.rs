use gpui::{Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window};

use super::folder_art::{FRONT_CORNER_RADIUS, STROKE_WIDTH, blend, rounded_corner, rounded_path};

const FRONT_CLOSED: [(f32, f32); 8] = [
    (26., 84.),
    (26., 27.),
    (30., 24.),
    (50., 24.),
    (59., 33.5),
    (92., 33.5),
    (96., 37.5),
    (96., 84.),
];
const FRONT_OPEN: [(f32, f32); 8] = [
    (26., 84.),
    (37., 52.5),
    (42., 49.),
    (56., 49.),
    (72., 49.),
    (95., 49.),
    (99., 53.),
    (87., 84.),
];
const REAR_CLOSED: [(f32, f32); 9] = [
    (46., 84.),
    (26., 84.),
    (26., 27.),
    (30., 24.),
    (50., 24.),
    (59., 33.5),
    (92., 33.5),
    (96., 37.5),
    (96., 49.),
];
const REAR_OPEN: [(f32, f32); 9] = [
    (46., 84.),
    (26., 84.),
    (26., 27.),
    (30., 24.),
    (50., 24.),
    (59., 33.5),
    (84., 33.5),
    (88., 37.5),
    (88., 49.),
];

pub(super) fn paint(
    opened: f32,
    unit: f32,
    map: impl Fn((f32, f32)) -> Point<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let mut builder = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: STROKE_WIDTH * unit,
        line_join: LineJoin::Round,
        line_cap: LineCap::Round,
        ..StrokeOptions::default()
    }));
    let front = blend(&FRONT_CLOSED, &FRONT_OPEN, opened);
    rounded_path(&front, FRONT_CORNER_RADIUS, &map, &mut builder);
    let rear = blend(&REAR_CLOSED, &REAR_OPEN, opened);
    builder.move_to(map(rear[0]));
    for corner in rear.windows(3) {
        let [prev, at, next] = [corner[0], corner[1], corner[2]];
        if let Some((before, after)) = rounded_corner(prev, at, next, FRONT_CORNER_RADIUS) {
            builder.line_to(map(before));
            builder.curve_to(map(after), map(at));
        }
    }
    builder.line_to(map(rear[rear.len() - 1]));
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_folder_is_one_outline_and_an_open_one_shows_its_back() {
        assert_eq!(REAR_CLOSED[1..8], FRONT_CLOSED[..7]);
        let (edge, bottom) = (REAR_CLOSED[8], FRONT_CLOSED[7]);
        assert!(edge.0 == bottom.0 && edge.1 < bottom.1);
        assert!(REAR_OPEN[2..8].iter().all(|back| back.1 < FRONT_OPEN[2].1));
        assert_eq!(REAR_OPEN[8].1, FRONT_OPEN[2].1);
    }
}
