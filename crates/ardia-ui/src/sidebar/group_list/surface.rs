use super::group_tint;
use crate::primitives::theme_bridge::hsla;
use crate::scale::px;
use crate::window::chrome::Chrome;
use ardia_state::groups::{GroupColor, TabGroup};
use ardia_theme::layout::sidebar;
use ardia_theme::tokens::opacity;
use gpui::{Hsla, Styled, div};

pub(crate) fn group_box(fill: Hsla, stroke: Hsla, opacity: f32) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(sidebar::group_radius()))
        .bg(fill)
        .border(px(sidebar::GROUP_BORDER))
        .border_color(stroke)
        .opacity(opacity)
}

pub fn group_surface(color: Option<GroupColor>, neutral: (Hsla, Hsla)) -> (Hsla, Hsla, bool) {
    if color == Some(GroupColor::NoColor) {
        return (Hsla::transparent_black(), Hsla::transparent_black(), false);
    }
    match group_tint(color) {
        Some(tint) => (
            hsla(tint).opacity(opacity::TINT_WASH),
            hsla(tint).opacity(opacity::TINT_HOVER),
            true,
        ),
        None => (neutral.0, neutral.1, false),
    }
}

pub fn sidebar_group_surface(c: &Chrome, group: &TabGroup) -> (Hsla, Hsla, bool) {
    let icon_layout = c.state.collapses_to_rail(c.window.id.as_str());
    group_surface(
        box_color(group.color, group.collapsed, icon_layout),
        (c.p.group_box, c.p.group_stroke),
    )
}

pub fn box_color(
    color: Option<GroupColor>,
    collapsed: bool,
    icon_layout: bool,
) -> Option<GroupColor> {
    if collapsed && icon_layout {
        Some(GroupColor::NoColor)
    } else {
        color
    }
}

pub(super) fn rail_bar(c: &Chrome, group: &TabGroup) -> Option<Hsla> {
    c.state
        .collapses_to_rail(c.window.id.as_str())
        .then(|| crate::sidebar::icon_rail::group_bar_ink(c, group.color))
}

#[cfg(test)]
mod tests {
    use super::{GroupColor, box_color};

    #[test]
    fn a_folded_group_drops_its_tint_only_in_the_icon_layout() {
        let green = Some(GroupColor::Green);
        assert_eq!(box_color(green, true, true), Some(GroupColor::NoColor));
        assert_eq!(box_color(green, false, true), green);
        assert_eq!(box_color(green, true, false), green);
        assert_eq!(box_color(None, true, false), None);
    }
}
