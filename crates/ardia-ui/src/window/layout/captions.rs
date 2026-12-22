use super::{LayoutInput, Rect};
use crate::window::caption_buttons::{Spot, WindowFrame, trailing_corner};
use ardia_theme::layout::toolbar;

pub(super) fn wants_corner(spot: Spot, frame: WindowFrame) -> bool {
    let platform = crate::window::caption_buttons::platform();
    crate::window::caption_buttons::wants_corner(platform, spot, frame)
}

pub fn caption_row_height(arc: bool, frame: WindowFrame) -> f32 {
    use crate::window::caption_buttons::{CAPTION_ROW_HEIGHT, caption_row, platform};
    if arc && caption_row(platform(), Spot::ArcSidebar, frame) {
        CAPTION_ROW_HEIGHT
    } else {
        0.0
    }
}

pub(super) fn caption_corner(
    card: Rect,
    row: &toolbar::ToolbarRow,
    input: &LayoutInput,
    toolbar: f32,
) -> Option<[f32; 2]> {
    let in_row = card.y + row.center;
    let spot = if !trailing_corner::drawn() {
        [card.right(), in_row]
    } else if toolbar > 0.0 {
        [input.width.max(1.0), in_row]
    } else {
        [input.width.max(1.0), ardia_theme::dusk::TITLE_BAND / 2.0]
    };
    (!input.full_screen).then_some(spot)
}

pub(super) fn bare_card_top(input: &LayoutInput, toolbar: f32, inset: f32) -> f32 {
    if toolbar <= 0.0 && !input.full_screen && trailing_corner::drawn() {
        inset.max(ardia_theme::dusk::TITLE_BAND)
    } else {
        inset
    }
}

pub(super) fn beside_sidebar_row([x, y]: [f32; 2], spot: Spot, row: f32, dock: f32) -> [f32; 2] {
    if spot == Spot::RightSidebar {
        [x, y + (row - y) * dock]
    } else {
        [x, y]
    }
}
