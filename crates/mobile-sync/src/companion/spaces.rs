use super::cycle::APP;
use super::view::{default_profile_id, live_profiles, visible};
use crate::js;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use sync_merge::{IndexMap, ScopeState, has_refused_files, pull_settled};
use sync_protocol::spaces::{
    COMPUTER, COMPUTER_SPACES, DELETED, HELD, OTHER_COMPUTERS, SPACES_SCOPE,
};

const ACCEPTED: &str = "deletedSpaces";
const DONE: &str = "done";
const UNSETTLED: &str = "unsettled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedSpace {
    pub space_id: String,
    pub record: String,
    pub fallback: Option<String>,
}

fn accepted(app: &ScopeState) -> Option<&Map<String, Value>> {
    app.other.get(ACCEPTED).and_then(Value::as_object)
}

fn strings<'a>(record: &'a Value, name: &str) -> Option<Vec<&'a str>> {
    let list = js::field(record, name)?.as_array()?;
    list.iter().map(Value::as_str).collect()
}

fn accounted_for(said: &ScopeState, id: &str) -> bool {
    let record = said.records.get(&format!("{COMPUTER_SPACES}{id}"));
    record.is_some_and(|record| !record.v.is_null())
}

fn all_arrived(state: &ScopeState) -> bool {
    state.joined
        && pull_settled(state)
        && !has_refused_files(state)
        && state.extra.values().all(Vec::is_empty)
}

fn every_computer_said(app: &ScopeState, said: &ScopeState) -> bool {
    all_arrived(app)
        && all_arrived(said)
        && app.records.iter().all(|(key, device)| {
            let Some(id) = key.strip_prefix("dev:") else {
                return true;
            };
            if device.v.is_null() {
                return accounted_for(said, id);
            }
            js::as_str(js::field(&device.v, "k")) == Some("phone")
                || js::as_str(js::field(&device.v, COMPUTER))
                    .is_some_and(|id| accounted_for(said, id))
        })
        && visible(said, COMPUTER_SPACES).all(|(_, record)| {
            strings(record, HELD).is_some()
                && strings(record, OTHER_COMPUTERS)
                    .is_some_and(|others| others.iter().all(|id| accounted_for(said, id)))
        })
}

fn is_held(said: &ScopeState, space: &str) -> bool {
    visible(said, COMPUTER_SPACES)
        .filter_map(|(_, record)| strings(record, HELD))
        .any(|held| held.contains(&space))
}

type Reports<'a> = BTreeMap<&'a str, i64>;

fn deletions(said: &ScopeState) -> BTreeMap<&str, Reports<'_>> {
    let mut deletions = BTreeMap::<&str, Reports<'_>>::new();
    for (key, record) in visible(said, COMPUTER_SPACES) {
        let deleted = js::field(record, DELETED).and_then(Value::as_object);
        for (space, at) in deleted.into_iter().flatten() {
            if let Some(at) = at.as_i64() {
                deletions.entry(space).or_default().insert(key, at);
            }
        }
    }
    deletions
}

fn is_done(entry: &Value) -> bool {
    js::field(entry, DONE).is_some()
}

fn is_unsettled(entry: &Value) -> bool {
    js::field(entry, UNSETTLED).is_some()
}

fn is_hidden(entry: &Value) -> bool {
    is_done(entry) || !is_unsettled(entry)
}

fn settled_entry(known: Option<&Value>, reports: Reports<'_>) -> Value {
    let mut entry = known
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut seen = match entry.remove("seen") {
        Some(Value::Object(seen)) => seen,
        _ => Map::new(),
    };
    let mut newer = false;
    let mut record = String::new();
    for (computer, at) in reports {
        let previous = seen.get(computer).and_then(Value::as_i64);
        newer |= previous.is_some_and(|last| at > last);
        seen.insert(
            computer.to_owned(),
            Value::from(previous.map_or(at, |last| last.max(at))),
        );
        for part in [computer, "=", &at.to_string(), ";"] {
            record.push_str(part);
        }
    }
    if newer || !entry.contains_key("h") {
        entry.remove(DONE);
        entry.insert("h".to_owned(), Value::String(record));
    }
    entry.remove(UNSETTLED);
    entry.insert("seen".to_owned(), Value::Object(seen));
    Value::Object(entry)
}

fn unsettled_entry(known: &Value, reports: Reports<'_>) -> Value {
    let mut entry = known.clone();
    let mut newer = false;
    if let Some(Value::Object(seen)) = entry.get_mut("seen") {
        for (computer, at) in reports {
            let last = seen.entry(computer).or_insert_with(|| Value::from(at));
            newer |= last.as_i64().is_some_and(|last| at > last);
        }
    }
    let waits = newer || !is_done(&entry);
    if let Value::Object(entry) = &mut entry {
        entry.remove(UNSETTLED);
        entry.extend(waits.then(|| (UNSETTLED.to_owned(), Value::Bool(true))));
    }
    entry
}

pub(super) fn computers_say_what_they_have(scopes: &IndexMap<String, ScopeState>) -> bool {
    scopes.contains_key(SPACES_SCOPE)
        || scopes.get(APP).is_some_and(|app| {
            visible(app, "dev:").any(|(_, device)| js::field(device, COMPUTER).is_some())
        })
}

pub(super) fn deleted_spaces(app: Option<&ScopeState>) -> Vec<String> {
    let accepted = app.and_then(accepted).into_iter().flatten();
    let hidden = accepted.filter(|(_, entry)| is_hidden(entry));
    hidden.map(|(space, _)| space.clone()).collect()
}

fn last_space(
    shown: &IndexMap<String, Value>,
    all: &IndexMap<String, Value>,
    next: &Map<String, Value>,
) -> Option<String> {
    [shown, all].into_iter().find_map(|spaces| {
        let mut left = spaces.clone();
        left.retain(|space, _| next.get(space).is_some_and(|entry| !is_done(entry)));
        default_profile_id(&left)
    })
}

pub(super) fn note_deleted_spaces(scopes: &mut IndexMap<String, ScopeState>) {
    let (Some(app), Some(said)) = (scopes.get(APP), scopes.get(SPACES_SCOPE)) else {
        return;
    };
    let certain = every_computer_said(app, said);
    let before = accepted(app).cloned().unwrap_or_default();
    let mut deletions = deletions(said);
    let known = before.keys().map(String::as_str);
    let spaces: BTreeSet<&str> = known.chain(deletions.keys().copied()).collect();
    let mut next = Map::new();
    for space in spaces {
        if is_held(said, space) {
            continue;
        }
        let known = before.get(space);
        let reports = deletions.remove(space).unwrap_or_default();
        if certain && !reports.is_empty() {
            next.insert(space.to_owned(), settled_entry(known, reports));
        } else if let Some(known) = known {
            next.insert(space.to_owned(), unsettled_entry(known, reports));
        }
    }
    let Some(app) = scopes.get_mut(APP) else {
        return;
    };
    let shown = live_profiles(Some(app));
    app.other.remove(ACCEPTED);
    let all = live_profiles(Some(app));
    if all
        .keys()
        .all(|space| next.get(space).is_some_and(is_hidden))
    {
        let last = last_space(&shown, &all, &next);
        for (space, entry) in &mut next {
            if last.as_ref().is_none_or(|last| last == space) {
                *entry = unsettled_entry(entry, Reports::new());
            }
        }
    }
    if !next.is_empty() {
        app.other.insert(ACCEPTED.to_owned(), Value::Object(next));
    }
}

pub(super) fn is_deleted(app: &ScopeState, space: &str) -> bool {
    let entry = accepted(app).and_then(|accepted| accepted.get(space));
    entry.is_some_and(is_hidden)
}

pub(super) fn is_held_back(app: Option<&ScopeState>, space: Option<&String>) -> bool {
    let entry = app
        .and_then(accepted)
        .and_then(|accepted| accepted.get(space?));
    entry.is_some_and(|entry| is_done(entry) == is_unsettled(entry))
}

pub(super) fn spaces_to_clear(app: Option<&ScopeState>) -> Vec<DeletedSpace> {
    let fallback = default_profile_id(&live_profiles(app));
    let accepted = app.and_then(accepted).into_iter().flatten();
    accepted
        .filter(|(_, entry)| !is_done(entry) && !is_unsettled(entry))
        .map(|(space, entry)| DeletedSpace {
            space_id: space.clone(),
            record: js::str_or(js::field(entry, "h"), "").to_owned(),
            fallback: fallback.clone(),
        })
        .collect()
}

pub(super) fn cleared(app: &mut ScopeState, space: &DeletedSpace) {
    if let Some(Value::Object(accepted)) = app.other.get_mut(ACCEPTED)
        && let Some(Value::Object(entry)) = accepted.get_mut(&space.space_id)
        && js::as_str(entry.get("h")) == Some(space.record.as_str())
    {
        entry.insert(DONE.to_owned(), Value::Bool(true));
    }
}
