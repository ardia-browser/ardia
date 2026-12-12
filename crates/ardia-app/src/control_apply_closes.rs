use ardia_state::groups::TabGroup;
use ardia_state::{BrowserState, TabId};
use serde_json::{Map, Value, json};

use crate::coordinator::AppCoordinator;

pub const CLOSED: &str = "closed";
pub const ASLEEP: &str = "asleep";
pub const ASKING: &str = "asking";

pub fn waits_for_page(c: &AppCoordinator, tab: &TabId) -> bool {
    c.bridge.lock().runtime(tab).closing
}

pub fn unloaded(c: &AppCoordinator, tab: &TabId) -> &'static str {
    if waits_for_page(c, tab) {
        ASKING
    } else {
        ASLEEP
    }
}

pub fn tab_close_outcomes(
    c: &AppCoordinator,
    state: &BrowserState,
    ids: &[TabId],
) -> Result<Option<Map<String, Value>>, TabId> {
    let mut outcomes = Map::new();
    for id in ids {
        let outcome = if state.tab(id.as_str()).is_none() {
            CLOSED
        } else if waits_for_page(c, id) {
            ASKING
        } else if state.in_pinned_container(id.as_str()) {
            ASLEEP
        } else {
            return Err(id.clone());
        };
        outcomes.insert(id.to_string(), json!(outcome));
    }
    Ok(outcomes.values().any(|o| o == ASKING).then_some(outcomes))
}

pub fn group_waits(
    c: &AppCoordinator,
    op: &str,
    group: &TabGroup,
) -> Result<Map<String, Value>, String> {
    let still_there = || format!("group {} is still there.", group.id);
    if op == "group.ungroup" {
        return Err(still_there());
    }
    let waiting: Vec<bool> = group.tab_ids.iter().map(|t| waits_for_page(c, t)).collect();
    if !waiting.contains(&true) {
        return Err(still_there());
    }
    Ok(group
        .tab_ids
        .iter()
        .zip(waiting)
        .map(|(t, waits)| (t.to_string(), json!(if waits { ASKING } else { CLOSED })))
        .collect())
}
