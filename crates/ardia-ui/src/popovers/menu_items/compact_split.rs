use super::*;

pub(super) fn entry(
    state: &BrowserState,
    split: &ardia_state::splits::SplitView,
) -> Option<MenuEntry> {
    let (key, label, icon) = if split.compact {
        ("expandSplit", "Expand Split View", Icon::Expand)
    } else {
        ("compactSplit", "Compact Split View", Icon::RectangleStack)
    };
    all_panes_are_loose_tiles(state, split).then(|| {
        MenuItem::new(key, label)
            .icon(icon)
            .msg(store(Action::SetSplitCompact {
                split: split.id.clone(),
                compact: !split.compact,
            }))
            .entry()
    })
}

fn all_panes_are_loose_tiles(state: &BrowserState, split: &ardia_state::splits::SplitView) -> bool {
    split.tab_ids().iter().all(|id| {
        state.tab(id.as_str()).is_some_and(|tab| {
            tab.pin.as_ref().is_some_and(TabPin::is_tile)
                && tab.pin.as_ref().and_then(TabPin::folder).is_none()
        })
    })
}
