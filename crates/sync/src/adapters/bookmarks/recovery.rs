use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value};
use state::sync::SyncDoc;
use state::sync_engine::IndexMap;
use state::sync_engine::scope::{ExtractContext, Extraction};
use state::{Action, BrowserStore, ProfileId};

use super::{BOOKMARK, CycleContext, keys_in, sync_key};
use crate::SyncEngine;

pub(crate) const REMOVALS: &str = "bookmarkRemovals";

pub struct BookmarkEdit {
    owner: ProfileId,
    removed: Map<String, Value>,
    restored: HashSet<String>,
}

fn scope(doc: &SyncDoc, owner: &ProfileId) -> Option<String> {
    let link = doc.profiles.get(owner.as_str())?;
    (doc.enabled && link.enabled && doc.types.get("bookmarks") == Some(&true))
        .then(|| crate::profile_scope(&link.sync_id))
}

impl BookmarkEdit {
    pub fn from_action(action: &Action, store: &BrowserStore) -> Option<Self> {
        let (profile, ids, undo) = match action {
            Action::RemoveBookmark { profile, id } => (profile, std::slice::from_ref(id), None),
            Action::RemoveBookmarks { profile, ids } => (profile, ids.as_slice(), None),
            Action::RestoreBookmarks { profile, removed } => (profile, &[][..], Some(removed)),
            _ => return None,
        };
        if profile.is_incognito() {
            return None;
        }
        let state = store.snapshot();
        let owner = state
            .profiles
            .get(profile)
            .and_then(|p| p.data_id.as_deref())
            .map(ProfileId::new)
            .unwrap_or_else(|| profile.clone());
        let mut edit = Self {
            owner,
            removed: Map::new(),
            restored: HashSet::new(),
        };
        if let Some(undo) = undo {
            edit.restored
                .extend(undo.nodes.iter().map(|n| n.id().to_string()));
        } else {
            let tree = state.bookmarks_of(profile)?;
            let keys = std::cell::LazyCell::new(|| keys_in(tree));
            for node in tree.removal_of(ids).nodes {
                let id = node.id();
                let key = if sync_key(&node).is_some() {
                    keys(id)
                } else {
                    id.to_string()
                };
                edit.removed
                    .insert(format!("{BOOKMARK}{key}"), id.to_string().into());
            }
        }
        Some(edit)
    }

    pub(super) fn record(self, doc: &mut SyncDoc) -> bool {
        let Some(scope) = scope(doc, &self.owner) else {
            return false;
        };
        update(doc, &scope, |pending| {
            pending.retain(|_, id| id.as_str().is_some_and(|id| !self.restored.contains(id)));
            pending.extend(self.removed);
        });
        true
    }
}

fn update(doc: &mut SyncDoc, scope: &str, edit: impl FnOnce(&mut Map<String, Value>)) {
    let Some(all) = doc
        .extra
        .entry(REMOVALS)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    else {
        return;
    };
    let Some(pending) = all
        .entry(scope)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    else {
        return;
    };
    edit(pending);
    if pending.is_empty() {
        all.remove(scope);
    }
    if all.is_empty() {
        doc.extra.shift_remove(REMOVALS);
    }
}

impl SyncEngine {
    pub fn record_bookmark_edit(self: &Arc<Self>, edit: BookmarkEdit) {
        if edit.record(&mut self.doc.lock()) {
            self.queue_setting_edit(|_| {}, |engine, _| engine.save_doc_now().is_ok(), None);
            self.note_store_edit();
        }
    }
}

pub(super) fn extraction(
    cycle: &CycleContext,
    profile: &ProfileId,
    cx: &ExtractContext,
    values: IndexMap<String, Value>,
) -> Extraction {
    let pending = {
        let mut doc = cycle.doc.lock();
        scope(&doc, profile).and_then(|scope| {
            doc.extra.get(REMOVALS)?.get(&scope)?;
            if !cx.has_overrides() {
                update(&mut doc, &scope, |keys| {
                    keys.retain(|key, _| cx.base_json(key).is_some() || values.contains_key(key));
                });
            }
            let keys = doc.extra.get(REMOVALS)?.get(&scope)?.as_object()?.clone();
            Some((scope, keys))
        })
    };
    let first = cx.state().extracted(BOOKMARK).is_none();
    let waiting: HashSet<_> = cx.state().unapplied.iter().collect();
    let mut result = Extraction::of(values);
    if first || !waiting.is_empty() {
        let mut protected = HashSet::new();
        for key in cx.base_keys(BOOKMARK) {
            if result.values.contains_key(&key)
                || pending
                    .as_ref()
                    .is_some_and(|(_, keys)| keys.contains_key(&key))
            {
                continue;
            }
            if waiting.contains(&key) {
                protected.insert(key);
            } else if first {
                result.restore.push(key.clone());
                protected.insert(key);
            }
        }
        result = result.ignoring(move |key| protected.contains(key));
    }
    if let Some((scope, keys)) = pending {
        let doc = cycle.doc.clone();
        result = result.on_published(move |published| {
            update(&mut doc.lock(), &scope, |pending| {
                pending.retain(|key, id| !published.contains(key) || keys.get(key) != Some(id));
            });
        });
    }
    result
}
