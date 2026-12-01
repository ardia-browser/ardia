use ardia_state::model::Orientation;
use ardia_state::splits::MAX_SPLIT_PANES;

use super::{Action, BrowserState, BrowserWindow, Icon, MenuItem, Msg, TabId, TabPin, store};

pub(super) fn item(
    state: &BrowserState,
    window: &BrowserWindow,
    selection: &[TabId],
) -> Option<MenuItem> {
    let n = selection.len();
    if n < 2 {
        return None;
    }
    for id in selection {
        let tab = state.tab(id.as_str())?;
        if tab.window_id != window.id
            || tab.profile_id != window.profile_id
            || tab.pin.as_ref().is_some_and(TabPin::is_tile)
            || state.split_of(id.as_str()).is_some()
        {
            return None;
        }
    }
    let title = crate::i18n::tf(
        "Open {count} Tabs in Split View",
        &[("count", &n.to_string())],
    );
    let item = MenuItem::new("splitSelection", title).icon(if n == 2 {
        Icon::Split
    } else {
        Icon::SplitThree
    });
    if n > MAX_SPLIT_PANES {
        return Some(item.enabled(false));
    }
    let mut tabs =
        crate::sidebar::model::shared_sections(state, window.id.as_str()).ordered_open_tabs();
    tabs.retain(|id| selection.contains(id));
    if tabs.len() != n {
        return None;
    }
    let first = tabs.first()?.clone();
    Some(
        item.msg(store(Action::SplitTabs {
            tabs,
            orientation: Orientation::Horizontal,
        }))
        .msg(store(Action::ActivateTab { tab: first }))
        .msg(Msg::Count("selection_splits"))
        .msg(Msg::CountBy("selection_split_tabs", n as u64)),
    )
}
