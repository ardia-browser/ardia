use std::rc::Rc;
use std::sync::Arc;

use engine::Rect;
use gpui::{IntoElement, canvas};
use state::WindowId;

use super::{PageSlots, device_frame};
use crate::UiHost;
use crate::window::layout;
use crate::window::place_at::PlaceAt;

pub(super) fn send(host: &Arc<dyn UiHost>, window: &WindowId, area: Option<(Rect, [i32; 2])>) {
    if let Some((area, dips)) = area {
        host.page_area(window.clone(), area, dips);
    }
}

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
