use std::sync::{Arc, OnceLock};
use std::time::Instant;

use ardia_state::{TabId, WindowId};
use gpui::{AnyElement, ScrollDelta, ScrollEvent, div, prelude::*};

use super::ScrollInput;
use crate::host::UiHost;
use crate::window::layout::Rect;

impl ScrollInput {
    pub fn of(event: &ScrollEvent, time: f64) -> Self {
        let (dx, dy, precise) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y), true),
            ScrollDelta::Lines(delta) => (delta.x, delta.y, false),
        };
        ScrollInput {
            phase: event.gesture_phase,
            momentum: event.momentum_phase,
            dx,
            dy,
            precise,
            time,
        }
    }
}

pub fn input_seconds() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

pub fn pane_at(panes: &[(TabId, Rect)], x: f32, y: f32) -> Option<&TabId> {
    panes
        .iter()
        .find(|(_, rect)| rect.contains(x, y))
        .map(|(tab, _)| tab)
}

pub fn swipe_area(
    host: Arc<dyn UiHost>,
    window: WindowId,
    panes: Vec<(TabId, Rect)>,
    content: AnyElement,
) -> AnyElement {
    div()
        .id("page-swipes")
        .absolute()
        .inset_0()
        .child(content)
        .on_scroll(move |event, _, cx| {
            let (x, y) = crate::scale::logical_point(event.position);
            let input = ScrollInput::of(event, input_seconds());
            if host.page_scroll(&window, pane_at(&panes, x, y), input) {
                cx.stop_propagation();
            }
        })
        .into_any_element()
}
