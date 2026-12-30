#[path = "../src/window/placement.rs"]
mod placement;

use gpui::{Bounds, point, px, size};

#[test]
fn without_a_display_the_window_bottom_is_at_the_appkit_origin() {
    for y in [-120., 0., 80., 1800.] {
        let bounds = Bounds::new(point(px(20.), px(y)), size(px(800.), px(600.)));
        assert_eq!(placement::window_top(bounds, None), 600.);
    }
}

#[test]
fn with_a_display_the_window_keeps_its_offset_from_the_top() {
    let bounds = Bounds::new(point(px(20.), px(80.)), size(px(800.), px(600.)));
    assert_eq!(placement::window_top(bounds, Some(1080.)), 1000.);
}
