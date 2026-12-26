use ardia_state::groups::TabGroup;
use ardia_state::{BrowserState, TabId};

use crate::sidebar::model::is_open_tab;
use crate::sidebar::row_look::{RowMarks, shown_marks};

pub(super) fn group_marks(
    state: &BrowserState,
    active: Option<&TabId>,
    group: &TabGroup,
) -> RowMarks {
    group
        .tab_ids
        .iter()
        .filter_map(|id| state.tab(id.as_str()))
        .filter(|tab| is_open_tab(state, tab))
        .map(|tab| shown_marks(state, tab, active == Some(&tab.id), false))
        .reduce(|a, b| RowMarks {
            faded: a.faded && b.faded,
            sleeping: a.sleeping && b.sleeping,
            dim_title: a.dim_title && b.dim_title,
        })
        .unwrap_or_default()
}
