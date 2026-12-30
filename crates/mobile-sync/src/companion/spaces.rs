use super::cycle::APP;
use super::view::{default_profile_id, live_profiles, visible};
use crate::js;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use sync_merge::{IndexMap, ScopeState, has_refused_files, pull_settled};
use sync_protocol::spaces::{
    COMPUTER, COMPUTER_SPACES, DELETED, HELD, OTHER_COMPUTERS, SPACES_SCOPE,
};

const HIDDEN: &str = "deletedSpaces";
const CLEAR: &str = "clear";
const WAITS: &str = "waits";
const DONE: &str = "done";

pub type SpaceReceipts = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedSpace {
    pub space_id: String,
    pub before: Option<String>,
    pub receipt: String,
    pub fallback: Option<String>,
}

#[derive(Default)]
pub(super) struct Deletions {
    pub clear: Vec<DeletedSpace>,
    pub keep: Vec<DeletedSpace>,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Receipt {
    seen: BTreeMap<String, i64>,
    nobody_had_it_at: String,
    came_back: bool,
}

impl Receipt {
    fn is_new(&self, reports: &Reports<'_>) -> bool {
        let latest = self.seen.values().max();
        reports.iter().any(|(computer, at)| {
            let known = self.seen.get(*computer);
            known.map_or(self.came_back && Some(at) > latest, |last| at > last)
        })
    }
}

fn hidden(app: &ScopeState) -> Option<&Map<String, Value>> {
    app.other.get(HIDDEN).and_then(Value::as_object)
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

fn held_at<'a>(said: &'a ScopeState, space: &str) -> Option<&'a String> {
    let holds = |record: &Value| strings(record, HELD).is_some_and(|held| held.contains(&space));
    let records = said.records.iter();
    let holding =
        records.filter(|(key, record)| key.starts_with(COMPUTER_SPACES) && holds(&record.v));
    holding.map(|(_, record)| &record.h).max()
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

pub(super) fn computers_say_what_they_have(scopes: &IndexMap<String, ScopeState>) -> bool {
    scopes.contains_key(SPACES_SCOPE)
        || scopes.get(APP).is_some_and(|app| {
            visible(app, "dev:").any(|(_, device)| js::field(device, COMPUTER).is_some())
        })
}

pub(super) fn deleted_spaces(app: Option<&ScopeState>) -> Vec<String> {
    let hidden = app.and_then(hidden).into_iter().flatten();
    hidden.map(|(space, _)| space.clone()).collect()
}

fn last_space(
    shown: &IndexMap<String, Value>,
    all: &IndexMap<String, Value>,
    states: &Map<String, Value>,
) -> Option<String> {
    [shown, all].into_iter().find_map(|spaces| {
        let mut left = spaces.clone();
        left.retain(|space, _| states.get(space).is_some_and(|state| state == CLEAR));
        default_profile_id(&left)
    })
}

pub(super) fn note_deleted_spaces(
    scopes: &mut IndexMap<String, ScopeState>,
    receipts: &SpaceReceipts,
) -> Deletions {
    let mut out = Deletions::default();
    let nothing = ScopeState::default();
    let Some(app) = scopes.get(APP) else {
        return out;
    };
    let said = scopes.get(SPACES_SCOPE).unwrap_or(&nothing);
    let certain = every_computer_said(app, said);
    let newest = said.records.values().map(|record| &record.h).max().cloned();
    let mut deletions = deletions(said);
    let known = receipts.keys().map(String::as_str);
    let spaces: BTreeSet<&str> = known.chain(deletions.keys().copied()).collect();
    let mut states = Map::new();
    for space in spaces {
        let before = receipts.get(space);
        let saved: Option<Receipt> =
            before.map(|receipt| serde_json::from_str(receipt).unwrap_or_default());
        let reports = deletions.remove(space).unwrap_or_default();
        let is_new = saved.as_ref().is_none_or(|saved| saved.is_new(&reports));
        let mut receipt = saved.clone().unwrap_or_default();
        let state = if let Some(at) = held_at(said, space) {
            receipt.came_back |= saved.is_some() && *at > receipt.nobody_had_it_at;
            None
        } else if is_new && certain {
            receipt.came_back = false;
            receipt.nobody_had_it_at = newest.clone().unwrap_or_default();
            for (computer, at) in reports {
                let last = receipt.seen.entry(computer.to_owned()).or_insert(at);
                *last = at.max(*last);
            }
            Some(CLEAR)
        } else if saved.is_none() || receipt.came_back {
            None
        } else {
            for (computer, at) in reports {
                receipt.seen.entry(computer.to_owned()).or_insert(at);
            }
            Some(if is_new { WAITS } else { DONE })
        };
        states.extend(state.map(|state| (space.to_owned(), Value::from(state))));
        let changes = saved.as_ref().is_some_and(|saved| *saved != receipt);
        let list = match state {
            Some(CLEAR) => &mut out.clear,
            _ if changes => &mut out.keep,
            _ => continue,
        };
        list.push(DeletedSpace {
            space_id: space.to_owned(),
            before: before.cloned(),
            receipt: serde_json::to_string(&receipt).unwrap_or_default(),
            fallback: None,
        });
    }
    let Some(app) = scopes.get_mut(APP) else {
        return out;
    };
    let shown = live_profiles(Some(app));
    app.other.remove(HIDDEN);
    let all = live_profiles(Some(app));
    if all.keys().all(|space| states.contains_key(space)) {
        let last = last_space(&shown, &all, &states);
        let stays = |space: &String| last.as_ref().is_none_or(|last| last == space);
        out.clear.retain(|deleted| !stays(&deleted.space_id));
        states.retain(|space, state| state != CLEAR || !stays(space));
    }
    if !states.is_empty() {
        app.other.insert(HIDDEN.to_owned(), Value::Object(states));
    }
    let fallback = default_profile_id(&live_profiles(Some(app)));
    for deleted in &mut out.clear {
        deleted.fallback.clone_from(&fallback);
    }
    out
}

pub(super) fn is_deleted(app: &ScopeState, space: &str) -> bool {
    hidden(app).is_some_and(|hidden| hidden.contains_key(space))
}

pub(super) fn is_held_back(app: Option<&ScopeState>, space: Option<&String>) -> bool {
    let state = app.and_then(hidden).and_then(|hidden| hidden.get(space?));
    state.is_some_and(|state| state != DONE)
}
