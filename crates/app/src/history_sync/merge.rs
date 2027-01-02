use std::collections::HashMap;
use std::sync::Arc;

use state::history::{History, HistoryEntry, earliest};

use super::load;

fn merge_history_entry(existing: &mut HistoryEntry, incoming: HistoryEntry) {
    let mut visit_times = std::mem::take(&mut existing.visit_times);
    visit_times.extend(incoming.visit_times);
    visit_times.sort_unstable();
    visit_times.dedup();
    existing.visit_times = visit_times;
    existing.earlier_visit = earliest([existing.earlier_visit, incoming.earlier_visit]);
    existing.keep_newest_visits();
    existing.visits = existing
        .visits
        .max(incoming.visits)
        .max(u32::try_from(existing.visit_times.len()).unwrap_or(u32::MAX));
    if incoming.last_visit > existing.last_visit {
        existing.url = incoming.url;
        existing.last_visit = incoming.last_visit;
        if !incoming.title.is_empty() {
            existing.title = incoming.title;
        }
        if incoming.favicon.is_some() {
            existing.favicon = incoming.favicon;
        }
    } else {
        if existing.title.is_empty() && !incoming.title.is_empty() {
            existing.title = incoming.title;
        }
        if existing.favicon.is_none() && incoming.favicon.is_some() {
            existing.favicon = incoming.favicon;
        }
    }
}

pub fn merged_history<'a>(
    engine: Vec<HistoryEntry>,
    kept: impl IntoIterator<Item = &'a HistoryEntry>,
) -> Vec<HistoryEntry> {
    let mut by_page: HashMap<String, HistoryEntry> = HashMap::with_capacity(engine.len());
    for entry in engine.into_iter().chain(kept.into_iter().cloned()) {
        let key = state::omnibox::suggest::page_key(&entry.url);
        match by_page.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut occupied) => {
                merge_history_entry(occupied.get_mut(), entry);
            }
            std::collections::hash_map::Entry::Vacant(vacant) => {
                vacant.insert(entry);
            }
        }
    }
    let mut list: Vec<HistoryEntry> = by_page.into_values().collect();
    list.sort_by_key(|entry| std::cmp::Reverse(entry.last_visit));
    list
}

pub(super) fn merge_delta(
    mut built: Arc<History>,
    expected: Option<&History>,
    current: &History,
) -> Option<Arc<History>> {
    let empty = History::default();
    let delta = current.changed_since(expected.unwrap_or(&empty))?;
    if !load::can_rebase(delta.removed.len(), delta.changed.len()) {
        return None;
    }
    let history = Arc::make_mut(&mut built);
    for entry in delta.changed {
        let merged = if let Some(existing) = history.get(&entry.url) {
            let mut merged = existing.clone();
            merge_history_entry(&mut merged, entry.clone());
            if entry.last_visit == existing.last_visit
                && let Some(base) = expected.and_then(|history| history.get(&entry.url))
            {
                if entry.title != base.title {
                    merged.title.clone_from(&entry.title);
                }
                if entry.favicon != base.favicon {
                    merged.favicon.clone_from(&entry.favicon);
                }
            }
            merged
        } else {
            entry.clone()
        };
        history.upsert(merged);
    }
    Some(built)
}
