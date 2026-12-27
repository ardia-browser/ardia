use ardia_state::model::EffectiveLayout;

use super::WindowFrame;
use super::round_row;
use crate::window::layout::ChromeLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    ArcSidebar,
    RightArcSidebar,
    RightArcRow,
    DiaSidebar,
    Strip,
    Bare,
    BareToolbar,
}

impl Spot {
    pub fn of(layout: &ChromeLayout) -> Spot {
        if layout.strip.is_some() {
            Spot::Strip
        } else if layout.controls.is_none() {
            Self::without_tabs(layout)
        } else if layout.layout == EffectiveLayout::ArcSidebar {
            Self::arc(
                layout.trailing,
                layout.sidebar_field,
                layout.sidebar_width,
                layout.window_frame,
            )
        } else {
            Spot::DiaSidebar
        }
    }

    pub fn arc(trailing: bool, field: bool, width: f32, frame: WindowFrame) -> Spot {
        if !trailing {
            Spot::ArcSidebar
        } else if field && round_row::fits(width, frame) {
            Spot::RightArcRow
        } else {
            Spot::RightArcSidebar
        }
    }

    pub(super) fn without_tabs(layout: &ChromeLayout) -> Spot {
        if layout.layout == EffectiveLayout::ArcSidebar {
            Spot::Bare
        } else {
            Spot::BareToolbar
        }
    }

    pub(super) fn sidebar(self) -> bool {
        self.arc_sidebar() || self == Spot::DiaSidebar
    }

    pub(super) fn arc_sidebar(self) -> bool {
        matches!(
            self,
            Spot::ArcSidebar | Spot::RightArcSidebar | Spot::RightArcRow
        )
    }

    pub(super) fn bare(self) -> bool {
        matches!(self, Spot::Bare | Spot::BareToolbar)
    }
}
