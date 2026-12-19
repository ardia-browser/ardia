use std::collections::HashMap;

use ardia_state::{BrowserState, TabId};

pub fn needing_titles(icons: &[(TabId, String)]) -> Vec<TabId> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (_, icon) in icons {
        if !icon.is_empty() {
            *seen.entry(icon.as_str()).or_default() += 1;
        }
    }
    icons
        .iter()
        .filter(|(_, icon)| icon.is_empty() || seen.get(icon.as_str()).copied().unwrap_or(0) > 1)
        .map(|(id, _)| id.clone())
        .collect()
}

pub fn title_needs(state: &BrowserState, window: &str) -> Vec<TabId> {
    title_needs_for(state, window, None)
}

pub(in crate::sidebar) fn title_needs_for(
    state: &BrowserState,
    window: &str,
    profile: Option<&ardia_state::ProfileId>,
) -> Vec<TabId> {
    let icons: Vec<(TabId, String)> = state
        .view_tabs(window, profile)
        .into_iter()
        .filter(|t| t.pin.is_none())
        .map(|t| {
            (
                t.id.clone(),
                t.custom_icon
                    .clone()
                    .or_else(|| t.favicon.clone())
                    .unwrap_or_default(),
            )
        })
        .collect();
    needing_titles(&icons)
}
