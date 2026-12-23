use gpui::Styled;

use crate::scale::px;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlotCorners {
    pub top: f32,
    pub bottom: f32,
}

impl SlotCorners {
    pub const fn round(top: f32, bottom: f32) -> Self {
        SlotCorners { top, bottom }
    }

    pub fn radii(&self) -> gpui::Corners<f32> {
        gpui::Corners {
            top_left: self.top,
            top_right: self.top,
            bottom_right: self.bottom,
            bottom_left: self.bottom,
        }
    }

    pub fn native(&self) -> gpui::Corners<gpui::Pixels> {
        self.radii().map(|radius| px(*radius))
    }

    pub fn shape<E: Styled>(&self, element: E) -> E {
        element.rounded_t(px(self.top)).rounded_b(px(self.bottom))
    }
}

pub fn page_corners(layout: &crate::window::layout::ChromeLayout) -> SlotCorners {
    let radius = layout.page_corner_radius();
    let squared_under_toolbar = layout.toolbar > 0.0 && !layout.top_bar();
    SlotCorners::round(if squared_under_toolbar { 0.0 } else { radius }, radius)
}
