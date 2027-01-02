use gpui::{Pixels, Point, ScrollDelta, point, px};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource};

use crate::fast::wayland_wheel::WheelScroll;
use crate::linux::SCROLL_LINES;

const CONTINUOUS_SCROLL_MULTIPLIER: f32 = 12.0;
const VERTICAL_SCROLL_MODIFIER: f32 = -1.0;
const HORIZONTAL_SCROLL_MODIFIER: f32 = -1.0;

pub(crate) struct PointerScroll {
    axis_source: AxisSource,
    frame_axis_source: Option<AxisSource>,
    axis_motion: Option<Point<f32>>,
    continuous_scroll_delta: Option<Point<Pixels>>,
    discrete_scroll_delta: Option<Point<f32>>,
    fast_wheel: WheelScroll,
    event_received: bool,
}

impl Default for PointerScroll {
    fn default() -> Self {
        Self {
            axis_source: AxisSource::Wheel,
            frame_axis_source: None,
            axis_motion: None,
            continuous_scroll_delta: None,
            discrete_scroll_delta: None,
            fast_wheel: WheelScroll::default(),
            event_received: false,
        }
    }
}

impl PointerScroll {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn axis_source(&mut self, source: AxisSource) {
        self.frame_axis_source = Some(source);
    }

    pub(crate) fn axis_stop(&mut self, axis: Axis) {
        self.fast_wheel.axis(axis).stop();
    }

    pub(crate) fn axis(&mut self, axis: Axis, value: f64) {
        self.event_received = true;
        let motion = self.axis_motion.get_or_insert(point(0.0, 0.0));
        match axis {
            Axis::VerticalScroll => motion.y += value as f32 * VERTICAL_SCROLL_MODIFIER,
            Axis::HorizontalScroll => motion.x += value as f32 * HORIZONTAL_SCROLL_MODIFIER,
            _ => {}
        }
    }

    pub(crate) fn axis_discrete(&mut self, axis: Axis, discrete: i32) {
        self.event_received = true;
        let scroll_delta = self.discrete_scroll_delta.get_or_insert(point(0.0, 0.0));
        match axis {
            Axis::VerticalScroll => {
                scroll_delta.y += discrete as f32 * VERTICAL_SCROLL_MODIFIER * SCROLL_LINES;
            }
            Axis::HorizontalScroll => {
                scroll_delta.x += discrete as f32 * HORIZONTAL_SCROLL_MODIFIER * SCROLL_LINES;
            }
            _ => {}
        }
    }

    pub(crate) fn axis_value120(&mut self, axis: Axis, value120: i32) {
        self.event_received = true;
        self.fast_wheel.axis(axis).mark_value120();
        let scroll_delta = self.discrete_scroll_delta.get_or_insert(point(0.0, 0.0));
        let wheel_percent = value120 as f32 / 120.0;
        match axis {
            Axis::VerticalScroll => {
                scroll_delta.y += wheel_percent * VERTICAL_SCROLL_MODIFIER * SCROLL_LINES;
            }
            Axis::HorizontalScroll => {
                scroll_delta.x += wheel_percent * HORIZONTAL_SCROLL_MODIFIER * SCROLL_LINES;
            }
            _ => {}
        }
    }

    pub(crate) fn frame(&mut self) -> Option<ScrollDelta> {
        if !self.event_received {
            return None;
        }
        self.event_received = false;

        let source = self.frame_axis_source.take().unwrap_or(self.axis_source);
        if source != self.axis_source {
            self.fast_wheel.stop();
            self.axis_source = source;
        }

        if let Some(motion) = self.axis_motion.take() {
            if self.axis_source == AxisSource::Wheel {
                if motion.x != 0.0 {
                    self.fast_wheel
                        .axis(Axis::HorizontalScroll)
                        .add_motion(motion.x);
                }
                if motion.y != 0.0 {
                    self.fast_wheel
                        .axis(Axis::VerticalScroll)
                        .add_motion(motion.y);
                }
            } else {
                let scroll_delta = self
                    .continuous_scroll_delta
                    .get_or_insert(point(px(0.0), px(0.0)));
                scroll_delta.x += px(motion.x * CONTINUOUS_SCROLL_MULTIPLIER);
                scroll_delta.y += px(motion.y * CONTINUOUS_SCROLL_MULTIPLIER);
            }
        }

        let continuous = self.continuous_scroll_delta.take();
        let discrete = self.discrete_scroll_delta.take();
        let discrete = self.fast_wheel.frame(discrete);
        if let Some(continuous) = continuous {
            Some(ScrollDelta::Pixels(continuous))
        } else {
            discrete.map(ScrollDelta::Lines)
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, px};
    use wayland_client::protocol::wl_pointer::{Axis, AxisSource};

    use super::{CONTINUOUS_SCROLL_MULTIPLIER, PointerScroll};
    use crate::linux::SCROLL_LINES;

    #[test]
    fn finger_axis_uses_the_chromium_mouse_wheel_delta() {
        let mut scroll = PointerScroll::default();
        scroll.axis_source(AxisSource::Finger);
        scroll.axis(Axis::VerticalScroll, 1.5);
        scroll.axis(Axis::VerticalScroll, 0.5);
        scroll.axis(Axis::HorizontalScroll, 2.0);
        match scroll.frame() {
            Some(ScrollDelta::Pixels(delta)) => {
                assert_eq!(delta.y, px(-2.0 * CONTINUOUS_SCROLL_MULTIPLIER));
                assert_eq!(delta.x, px(-2.0 * CONTINUOUS_SCROLL_MULTIPLIER));
            }
            other => panic!("expected pixel scroll, got {other:?}"),
        }
    }

    #[test]
    fn axis_before_axis_source_in_a_frame_is_finger_scroll() {
        let mut scroll = PointerScroll::default();
        scroll.axis(Axis::VerticalScroll, 1.0);
        scroll.axis_source(AxisSource::Finger);
        match scroll.frame() {
            Some(ScrollDelta::Pixels(delta)) => {
                assert_eq!(delta.y, px(-CONTINUOUS_SCROLL_MULTIPLIER));
            }
            other => panic!("expected pixel scroll, got {other:?}"),
        }
    }

    #[test]
    fn finger_scroll_after_pointer_leave_is_still_finger() {
        let mut scroll = PointerScroll::default();
        scroll.axis_source(AxisSource::Finger);
        scroll.axis(Axis::VerticalScroll, 1.0);
        let _ = scroll.frame();
        scroll.reset();
        scroll.axis(Axis::VerticalScroll, 1.0);
        scroll.axis_source(AxisSource::Finger);
        match scroll.frame() {
            Some(ScrollDelta::Pixels(delta)) => {
                assert_eq!(delta.y, px(-CONTINUOUS_SCROLL_MULTIPLIER));
            }
            other => panic!("expected pixel scroll, got {other:?}"),
        }
    }

    #[test]
    fn wheel_axis_keeps_discrete_line_scrolling() {
        let mut scroll = PointerScroll::default();
        scroll.axis_source(AxisSource::Wheel);
        scroll.axis(Axis::VerticalScroll, 10.0);
        match scroll.frame() {
            Some(ScrollDelta::Lines(delta)) => {
                assert!((delta.y + SCROLL_LINES).abs() < 1e-4, "scrolled {delta:?}");
            }
            other => panic!("expected line scroll, got {other:?}"),
        }
    }

    #[test]
    fn source_change_within_a_frame_applies_to_that_frame() {
        let mut scroll = PointerScroll::default();
        scroll.axis_source(AxisSource::Finger);
        scroll.axis(Axis::VerticalScroll, 1.0);
        let _ = scroll.frame();
        scroll.axis(Axis::VerticalScroll, 10.0);
        scroll.axis_source(AxisSource::Wheel);
        match scroll.frame() {
            Some(ScrollDelta::Lines(delta)) => {
                assert!((delta.y + SCROLL_LINES).abs() < 1e-4, "scrolled {delta:?}");
            }
            other => panic!("expected line scroll, got {other:?}"),
        }
    }

    #[test]
    fn frame_without_events_is_empty() {
        let mut scroll = PointerScroll::default();
        assert!(scroll.frame().is_none());
    }
}
