use super::*;

pub(super) fn close_gone(
    cx: &CycleContext,
    gone: Vec<TabId>,
    changed: &IndexSet<String>,
    records: &ApplyRecords,
    open_at_extract: Option<&HashSet<String>>,
) -> bool {
    let s = cx.host.state();
    let (tabs, closing): (Vec<TabId>, HashSet<String>) = gone
        .into_iter()
        .filter_map(|id| {
            let key = s.tab(id.as_str())?.pin_key();
            open_at_extract
                .is_none_or(|open| open.contains(key))
                .then(|| (id, format!("{OPEN_TAB}{key}")))
        })
        .unzip();
    let close = Action::CloseTabsClosedElsewhere { tabs };
    if closing.is_empty() || cx.host.dispatch(close).is_ok() {
        return true;
    }
    for key in changed.iter().filter(|key| !closing.contains(*key)) {
        records.landed(key);
    }
    false
}

pub(super) fn newly_cleaned_up(
    prev: &BrowserState,
    next: &BrowserState,
) -> HashSet<(ProfileId, String)> {
    if Arc::ptr_eq(&prev.closed, &next.closed) {
        return HashSet::new();
    }
    let before: HashSet<&str> = prev
        .closed
        .cleaned_tabs
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    next.closed
        .cleaned_tabs
        .iter()
        .filter(|c| !before.contains(c.id.as_str()))
        .filter_map(|c| Some((c.tab.profile_id.clone(), cleaned_key(c)?)))
        .collect()
}
