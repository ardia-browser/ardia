use gpui::{InteractiveElement, Pixels, Point, px};

use crate::style::CompiledStyle;

pub(crate) const KEEPS_SCROLL: &str = "overscroll-contain";

pub fn keep_scroll<E: InteractiveElement>(element: E, style: Option<&CompiledStyle>) -> E {
    if style.is_some_and(|style| style.keeps_scroll) {
        element.on_scroll(|_, window, _| window.take_scroll())
    } else {
        element
    }
}

pub(crate) fn keeps_wheel(
    delta: Point<Pixels>,
    room: Point<Pixels>,
    across: bool,
    down: bool,
) -> bool {
    if delta.y.abs() >= delta.x.abs() {
        down && room.y > px(0.0)
    } else {
        across && room.x > px(0.0)
    }
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn a_scroll_area_keeps_the_wheel_only_along_a_way_it_can_go() {
        let wheel = |x: f32, y: f32| point(px(x), px(y));
        let tall = wheel(0.0, 400.0);
        assert!(keeps_wheel(wheel(1.0, -12.0), tall, false, true));
        assert!(!keeps_wheel(wheel(-12.0, 1.0), tall, false, true));
        assert!(!keeps_wheel(
            wheel(0.0, -12.0),
            wheel(0.0, 0.0),
            false,
            true
        ));
        let wide = wheel(400.0, 0.0);
        assert!(keeps_wheel(wheel(-12.0, 1.0), wide, true, false));
        assert!(!keeps_wheel(wheel(0.0, -12.0), wide, true, false));
        assert!(keeps_wheel(wheel(-12.0, 1.0), wide, true, true));
        assert!(!keeps_wheel(wheel(0.0, -12.0), wide, true, true));
    }
}
