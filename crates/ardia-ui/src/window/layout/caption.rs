use super::*;

pub fn window_corner_in(measured: Option<crate::host::WindowCorner>) -> crate::host::WindowCorner {
    let plausible = |radius: f32| radius.is_finite() && radius >= 0.0;
    let corner = measured
        .filter(|corner| plausible(corner.current) && plausible(corner.windowed))
        .unwrap_or(crate::host::WindowCorner::same(WINDOW_CORNER_RADIUS));
    let scale = crate::scale::current();
    crate::host::WindowCorner {
        current: corner.current / scale,
        windowed: corner.windowed / scale,
    }
}

pub(super) fn wants_corner(spot: crate::window::caption_buttons::Spot, frame: WindowFrame) -> bool {
    let platform = crate::window::caption_buttons::platform();
    crate::window::caption_buttons::wants_corner(platform, spot, frame)
}

pub fn caption_row_height(arc: bool, frame: WindowFrame) -> f32 {
    use crate::window::caption_buttons::{CAPTION_ROW_HEIGHT, Spot, caption_row, platform};
    if arc && caption_row(platform(), Spot::ArcSidebar, frame) {
        CAPTION_ROW_HEIGHT
    } else {
        0.0
    }
}

pub(super) fn caption_corner(
    card: Rect,
    row: &toolbar::ToolbarRow,
    full_screen: bool,
) -> Option<[f32; 2]> {
    (!full_screen).then(|| [card.right(), card.y + row.center])
}
