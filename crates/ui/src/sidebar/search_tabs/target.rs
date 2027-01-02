use gpui::ElementId;
use state::{Action, WindowId};

use super::{Row, RowKind};
use crate::msg::Msg;
use crate::sidebar::tab_row;

pub(super) fn chosen_msg(row: &Row, window: &WindowId) -> Msg {
    match &row.kind {
        RowKind::Tab { id, .. } => Msg::SwitchToTab(id.clone()),
        RowKind::Closed { id, .. } => Msg::Store(Action::RestoreClosed {
            id: id.clone(),
            window: Some(window.clone()),
        }),
    }
}

pub(super) fn row_id(section: &'static str, kind: &RowKind) -> ElementId {
    match kind {
        RowKind::Tab { id, .. } => tab_row::row_id(section, id.as_str()),
        RowKind::Closed { id, .. } => tab_row::row_id(section, id.as_str()),
    }
}
