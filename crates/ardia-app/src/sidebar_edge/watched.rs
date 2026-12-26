use ardia_ui::sidebar::edge_peek::{SidebarEdgeSink, SidebarEdgeWatch};
use objc2::rc::Weak;
use objc2::runtime::AnyObject;

use crate::sidebar_edge::{Frame, far_outside};

pub(super) struct Watched {
    pub(super) window: Weak<AnyObject>,
    pub(super) watch: SidebarEdgeWatch,
    pub(super) sink: SidebarEdgeSink,
    counted_far: bool,
}

impl Watched {
    pub(super) fn new(window: &AnyObject, watch: SidebarEdgeWatch, sink: SidebarEdgeSink) -> Self {
        Self {
            window: Weak::new(window),
            watch,
            sink,
            counted_far: false,
        }
    }

    pub(super) fn in_place_of(mut self, previous: Option<&Self>) -> Self {
        self.counted_far = self.watch.out && previous.is_some_and(|entry| entry.counted_far);
        self
    }

    pub(super) fn held_by_press_at(&self, x: f64) -> bool {
        self.watch.while_pressed
            && self.window.load().is_some_and(|window| {
                !far_outside(x, super::window_frame(&window), self.watch.trailing)
            })
    }

    pub(super) fn first_held_far_outside(&mut self, x: f64, frame: Frame) -> bool {
        self.watch.out
            && far_outside(x, frame, self.watch.trailing)
            && !std::mem::replace(&mut self.counted_far, true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use objc2::runtime::NSObject;

    use super::*;

    #[test]
    fn a_peek_held_far_outside_counts_once_until_it_closes() {
        let window = NSObject::new();
        let entry = |hold: f32, out: bool| {
            let watch = SidebarEdgeWatch {
                hold,
                trailing: false,
                while_pressed: out,
                out,
            };
            Watched::new(&window, watch, Arc::new(|_| {}))
        };
        let frame = Frame {
            min_x: 400.0,
            min_y: 100.0,
            max_x: 1400.0,
            max_y: 800.0,
        };
        let mut hidden = entry(3.0, false);
        assert!(!hidden.first_held_far_outside(200.0, frame));
        let mut out = entry(239.0, true).in_place_of(Some(&hidden));
        assert!(!out.first_held_far_outside(390.0, frame));
        assert!(out.first_held_far_outside(200.0, frame));
        assert!(!out.first_held_far_outside(100.0, frame));
        let mut resized = entry(300.0, true).in_place_of(Some(&out));
        assert!(!resized.first_held_far_outside(200.0, frame));
        let closed = entry(3.0, false).in_place_of(Some(&resized));
        let mut again = entry(300.0, true).in_place_of(Some(&closed));
        assert!(again.first_held_far_outside(200.0, frame));
    }
}
