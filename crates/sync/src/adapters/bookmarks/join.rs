use std::collections::{HashMap, HashSet};

use super::{
    ApplyRecords, BOOKMARK, BookmarkTree, IndexMap, Value, applied_tree, extract_values, record_id,
    utf16_order,
};
use crate::adapters::pinned::claims::joining;

pub(super) struct Join {
    removed: HashSet<String>,
}

impl Join {
    pub(super) fn new(records: &ApplyRecords) -> Option<Self> {
        if records.joined && !joining(records.state()) {
            return None;
        }
        let state = records.state();
        let removed = state
            .records
            .iter()
            .filter(|(key, record)| key.starts_with(BOOKMARK) && record.v.is_null())
            .map(|(key, _)| key.clone())
            .chain(state.base_keys_with(BOOKMARK))
            .collect();
        Some(Self { removed })
    }
}

#[derive(Hash, Eq, PartialEq)]
enum Sibling {
    Folder(String),
    Url(String),
}

fn sibling(value: &Value) -> Option<Sibling> {
    match value["k"].as_str()? {
        "f" => Some(Sibling::Folder(value["t"].as_str()?.to_owned())),
        "u" => {
            let url = value["u"].as_str()?.trim();
            let address = url::Url::parse(url)
                .map(|parsed| parsed.to_string())
                .unwrap_or_else(|_| url.to_owned());
            Some(Sibling::Url(address))
        }
        _ => None,
    }
}

pub(super) fn build(
    tree: &BookmarkTree,
    visible: &IndexMap<String, Value>,
    join: Option<&Join>,
    now: i64,
) -> Option<BookmarkTree> {
    let Some(join) = join else {
        return applied_tree(tree, visible, now);
    };
    let local = extract_values(tree, &|_| None);
    let mut candidates = HashMap::<(String, Sibling), Vec<(&str, &str)>>::new();
    for (key, value) in visible {
        if !local.contains_key(key)
            && let Some(item) = sibling(value)
        {
            let parent = value["p"].as_str()?.to_owned();
            candidates
                .entry((parent, item))
                .or_default()
                .push((value["pos"].as_str()?, record_id(BOOKMARK, key)));
        }
    }
    for group in candidates.values_mut() {
        group.sort_unstable_by(|a, b| b.0.cmp(a.0).then_with(|| utf16_order(b.1, a.1)));
    }
    let mut merged = visible.clone();
    let mut parents = HashMap::<String, &str>::new();
    for (key, mut value) in local {
        if visible.contains_key(&key) || join.removed.contains(&key) {
            continue;
        }
        let parent = value["p"].as_str()?;
        if let Some(mapped) = parents.get(parent) {
            value["p"] = Value::from(*mapped);
        }
        let identity = (value["p"].as_str()?.to_owned(), sibling(&value)?);
        if let Some((_, remote)) = candidates.get_mut(&identity).and_then(Vec::pop) {
            if value["k"] == "f" {
                parents.insert(record_id(BOOKMARK, &key).to_owned(), remote);
            }
        } else {
            merged.insert(key, value);
        }
    }
    applied_tree(tree, &merged, now)
}
