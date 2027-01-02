use gpui::prelude::*;
use gpui::{AnyElement, div};
use state::tabs::Tab;

use crate::window::chrome::Chrome;
use crate::window::layout::RoundEach;

pub(super) fn after_slide(
    c: &Chrome,
    tab: &Tab,
    corners: gpui::Corners<f32>,
) -> Option<AnyElement> {
    c.host.page_waits_for_slide(&tab.id).then(|| {
        div()
            .debug_selector(|| "web-after-slide".into())
            .size_full()
            .round_each(corners)
            .continuous_corners()
            .bg(c.p.card)
            .into_any_element()
    })
}
