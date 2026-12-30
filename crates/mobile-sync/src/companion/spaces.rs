use super::cycle::APP;
use super::view::{default_profile_id, live_profiles, visible};
use crate::js;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Write;
use sync_merge::{IndexMap, ScopeState, pull_settled};
use sync_protocol::spaces::{
    COMPUTER, COMPUTER_SPACES, DELETED, HELD, OTHER_COMPUTERS, SPACES_SCOPE,
};

const ACCEPTED: &str = "deletedSpaces";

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
    state.joined && pull_settled(state) && state.extra.values().all(Vec::is_empty)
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

fn deletions(said: &ScopeState) -> BTreeMap<&str, BTreeMap<&str, i64>> {
    let mut deletions = BTreeMap::new();
    for (key, record) in visible(said, COMPUTER_SPACES) {
        let deleted = js::field(record, DELETED).and_then(Value::as_object);
        for (space, at) in deleted.into_iter().flatten() {
            if let Some(at) = at.as_i64() {
                deletions
                    .entry(space.as_str())
                    .or_insert_with(BTreeMap::new)
                    .insert(key.as_str(), at);
            }
        }
    }
    deletions
}

fn deletion_entry(known: Option<&Value>, reports: &BTreeMap<&str, i64>) -> Value {
    let mut entry = known
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut seen = match entry.remove("seen") {
        Some(Value::Object(seen)) => seen,
        _ => Map::new(),
    };
    let mut newer = false;
    for (&computer, &at) in reports {
        let last = seen.get(computer).and_then(Value::as_i64);
        newer |= last.is_some_and(|last| at > last);
        if last.is_none_or(|last| at > last) {
            seen.insert(computer.to_owned(), json!(at));
        }
    }
    if entry.contains_key("h") && !newer {
        entry.insert("seen".into(), Value::Object(seen));
        return Value::Object(entry);
    }
    let mut record = String::new();
    for (computer, at) in reports {
        let _ = write!(record, "{computer}={at};");
    }
    json!({ "h": record, "seen": seen })
}

pub(super) fn computers_say_what_they_have(scopes: &IndexMap<String, ScopeState>) -> bool {
    scopes.contains_key(SPACES_SCOPE)
        || scopes.get(APP).is_some_and(|app| {
            visible(app, "dev:").any(|(_, device)| js::field(device, COMPUTER).is_some())
        })
}

pub(super) fn note_deleted_spaces(scopes: &mut IndexMap<String, ScopeState>) {
    let (Some(app), Some(said)) = (scopes.get(APP), scopes.get(SPACES_SCOPE)) else {
        return;
    };
    let certain = every_computer_said(app, said);
    let mut next = Map::new();
    for (space, reports) in deletions(said) {
        let known = accepted(app).and_then(|before| before.get(space));
        if is_held(said, space) {
            continue;
        }
        if certain {
            next.insert(space.to_owned(), deletion_entry(known, &reports));
        } else if let Some(done) = known.filter(|entry| js::field(entry, "done").is_some()) {
            next.insert(space.to_owned(), done.clone());
        }
    }
    let Some(app) = scopes.get_mut(APP) else {
        return;
    };
    app.other.remove(ACCEPTED);
    if live_profiles(Some(app))
        .keys()
        .any(|space| !next.contains_key(space))
        && !next.is_empty()
    {
        app.other.insert(ACCEPTED.to_owned(), Value::Object(next));
    }
}

pub(super) fn is_deleted(app: &ScopeState, space: &str) -> bool {
    accepted(app).is_some_and(|accepted| accepted.contains_key(space))
}

pub(super) fn waits_to_be_cleared(app: Option<&ScopeState>, space: Option<&String>) -> bool {
    let entry = app
        .and_then(accepted)
        .and_then(|accepted| accepted.get(space?));
    entry.is_some_and(|entry| js::field(entry, "done").is_none())
}

pub(super) fn spaces_to_clear(app: Option<&ScopeState>) -> Vec<DeletedSpace> {
    let fallback = default_profile_id(&live_profiles(app));
    let accepted = app.and_then(accepted).into_iter().flatten();
    accepted
        .filter(|(space, _)| waits_to_be_cleared(app, Some(space)))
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
        entry.insert("done".into(), Value::Bool(true));
    }
}
