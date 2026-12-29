use ardia_state::model::EffectiveLayout;

use crate::window::layout::ChromeLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    ArcSidebar,
    RightArcSidebar,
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
        } else {
            Self::in_sidebar(
                layout.layout == EffectiveLayout::ArcSidebar,
                layout.trailing,
            )
        }
    }

    pub fn in_sidebar(arc: bool, trailing: bool) -> Spot {
        match (arc, trailing) {
            (true, false) => Spot::ArcSidebar,
            (true, true) => Spot::RightArcSidebar,
            (false, _) => Spot::DiaSidebar,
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
        matches!(self, Spot::ArcSidebar | Spot::RightArcSidebar)
    }

    pub(super) fn bare(self) -> bool {
        matches!(self, Spot::Bare | Spot::BareToolbar)
    }
}
