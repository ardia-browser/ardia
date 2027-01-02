use std::rc::Rc;

use gpui::{IntoElement, canvas};

use super::{PageSlots, device_frame};
use crate::window::layout;
use crate::window::place_at::PlaceAt;

impl PageSlots {
    pub(crate) fn measure_area(&self, card: layout::Rect, bars: f32) -> impl IntoElement {
        let area = layout::Rect::new(card.x, card.y + bars, card.w, (card.h - bars).max(0.0));
        let measured = Rc::clone(&self.0);
        canvas(
            move |bounds, window, _| {
                let bounds = window.visible_native_view_bounds(bounds);
                let dips = window.native_view_size(bounds);
                measured.borrow_mut().area = device_frame(bounds, window.scale_factor())
                    .zip(dips)
                    .map(|(frame, dips)| (frame, [dips.width, dips.height]));
            },
            |_, (), _, _| {},
        )
        .place_at(area)
    }
}
