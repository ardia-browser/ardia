use crate::scale::px;
use crate::window::chrome::Chrome;
use gpui::Styled;

pub(super) fn pane_corners(div: gpui::Div, c: &Chrome) -> gpui::Div {
    let top = px(if c.layout.toolbar > 0.0 {
        0.0
    } else {
        c.layout.frame.radius
    });
    let bottom = px(c.layout.page_bottom_radius());
    div.rounded_tl(top)
        .rounded_tr(top)
        .rounded_bl(bottom)
        .rounded_br(bottom)
}
