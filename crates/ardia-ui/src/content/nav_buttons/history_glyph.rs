use super::*;

pub fn history_glyph(direction: HistoryDirection, arrows: bool) -> Icon {
    match (direction, arrows) {
        (HistoryDirection::Back, false) => Icon::ChevronLeft,
        (HistoryDirection::Forward, false) => Icon::ChevronRight,
        (HistoryDirection::Back, true) => Icon::ArrowLeft,
        (HistoryDirection::Forward, true) => Icon::ArrowRight,
    }
}
