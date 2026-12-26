use std::rc::Rc;

use ardia_engine::Rect;
use gpui::{Bounds, IntoElement, Pixels, canvas};

use super::PageSlots;
use crate::window::layout;
use crate::window::place_at::PlaceAt;

impl PageSlots {
    pub(crate) fn measure_area(&self, card: layout::Rect, bars: f32) -> impl IntoElement {
        let area = layout::Rect::new(card.x, card.y + bars, card.w, (card.h - bars).max(0.0));
        let measured = Rc::clone(&self.0);
        canvas(
            move |bounds, window, _| {
                let bounds = window.visible_native_view_bounds(bounds);
                measured.borrow_mut().area = device_frame(bounds, window.scale_factor());
            },
            |_, (), _, _| {},
        )
        .place_at(area)
    }
}

pub(super) fn device_frame(bounds: Bounds<Pixels>, scale: f32) -> Option<Rect> {
    let snap = |edge: Pixels| {
        let scaled = f32::from(edge) * scale;
        f64::from((scaled.abs() - 0.5).ceil().copysign(scaled))
    };
    let left = snap(bounds.left());
    let top = snap(bounds.top());
    let frame = Rect::new(
        left,
        top,
        snap(bounds.right()) - left,
        snap(bounds.bottom()) - top,
    );
    (frame.is_valid() && frame.width > 0.0 && frame.height > 0.0).then_some(frame)
}
