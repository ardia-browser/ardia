use std::collections::HashMap;
use std::sync::Arc;

use ardia_state::reading_list::{MAX_READING_LIST_ITEMS, ReadingList, ReadingListItem, is_web_url};
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_state::{BrowserState, ProfileId};
use serde_json::{Value, json};

use super::{CycleContext, InTodaysNames, READING_LIST, data_engine, record_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingListValue {
    pub t: String,
    pub a: i64,
    pub r: Option<i64>,
}

impl ReadingListValue {
    pub fn to_value(&self) -> Value {
        json!({ "t": self.t, "a": self.a, "r": self.r })
    }
}

pub fn reading_list_value(value: Option<&Value>) -> Option<ReadingListValue> {
    let v = value?.as_object()?;
    let t = v.get("t")?.as_str()?.to_owned();
    let a = v
        .get("a")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())? as i64;
    let r = match v.get("r") {
        None | Some(Value::Null) => None,
        Some(other) => Some(other.as_f64().filter(|n| n.is_finite())? as i64),
    };
    Some(ReadingListValue {
        t,
        a: a.max(0),
        r: r.map(|n| n.max(0)),
    })
}

pub fn local_value(item: &ReadingListItem) -> ReadingListValue {
    ReadingListValue {
        t: item.title.clone(),
        a: item.added_at,
        r: item.read_at,
    }
}

fn is_syncable_key_url(url: &str) -> bool {
    url.trim() == url && is_web_url(url)
}

fn floor_of(list: &ReadingList) -> Option<i64> {
    (list.len() >= MAX_READING_LIST_ITEMS)
        .then(|| list.items().map(|i| i.added_at).min().unwrap_or(0))
}

pub fn extract_values(list: &ReadingList) -> IndexMap<String, Value> {
    let mut values = IndexMap::new();
    for item in list.items() {
        if !is_syncable_key_url(&item.url) {
            continue;
        }
        values.insert(
            format!("{READING_LIST}{}", item.url),
            local_value(item).to_value(),
        );
    }
    values
}

pub fn apply_to_list(
    current: &ReadingList,
    visible: &IndexMap<String, Value>,
    changed: &IndexSet<String>,
) -> Option<ReadingList> {
    let mut next = current.clone();
    let mut touched = false;
    for key in changed {
        let url = record_id(READING_LIST, key);
        if !is_syncable_key_url(url) {
            continue;
        }
        match visible.get(key) {
            Some(value) => {
                if let Some(parsed) = reading_list_value(Some(value)) {
                    touched |= next.save(url, &parsed.t, parsed.a, parsed.r);
                }
            }
            None => {
                touched |= next.remove(url);
            }
        }
    }
    touched.then_some(next)
}

fn merged_state(
    state: &BrowserState,
    profile: &ProfileId,
    visible: &IndexMap<String, Value>,
    changed: &IndexSet<String>,
) -> Option<BrowserState> {
    if !state.profiles.is_empty() && !state.profiles.contains_key(profile) {
        return None;
    }
    let key = state.engine_profile(profile);
    let current = state
        .reading_list
        .get(&key)
        .map(|list| list.as_ref().clone())
        .unwrap_or_default();
    let next_list = apply_to_list(&current, visible, changed)?;
    let mut next = state.clone();
    Arc::make_mut(&mut next.reading_list).insert(key, Arc::new(next_list));
    Some(next)
}

pub struct ReadingListAdapter {
    cx: CycleContext,
    profile: ProfileId,
}

pub fn adapter(cx: &CycleContext, profile: &ProfileId) -> Box<dyn Adapter> {
    Box::new(InTodaysNames(ReadingListAdapter {
        cx: cx.clone(),
        profile: profile.clone(),
    }))
}

impl Adapter for ReadingListAdapter {
    fn prefix(&self) -> &str {
        READING_LIST
    }

    fn extract_uses_base(&self) -> bool {
        true
    }

    fn extracts_only_from(&self) -> Option<u64> {
        let state = self.cx.view.profile_view(&self.profile)?;
        Some(
            state
                .reading_list_of(&self.profile)
                .map_or(0, |list| Arc::as_ptr(list) as u64),
        )
    }

    fn edited_at(&self, value: &Value) -> Option<i64> {
        reading_list_value(Some(value)).map(|v| v.r.map_or(v.a, |r| r.max(v.a)))
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.profile_view(&self.profile)?;
        let list = state.reading_list_of(&self.profile);
        let values = list.map(|l| extract_values(l)).unwrap_or_default();
        let floor = list.and_then(|l| floor_of(l));
        let base_added: HashMap<String, i64> = if floor.is_some() {
            cx.base_keys(READING_LIST)
                .into_iter()
                .filter_map(|key| reading_list_value(cx.base(&key).as_ref()).map(|v| (key, v.a)))
                .collect()
        } else {
            HashMap::new()
        };
        Some(Extraction::of(values).ignoring(move |key| {
            let url = record_id(READING_LIST, key);
            if !is_syncable_key_url(url) {
                return true;
            }
            floor.is_some_and(|f| base_added.get(key).is_some_and(|a| *a <= f))
        }))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        if changed.is_empty() {
            return true;
        }
        let state = self.cx.host.state();
        let current = state
            .reading_list_of(&self.profile)
            .map(|list| list.as_ref().clone())
            .unwrap_or_default();
        if apply_to_list(&current, visible, changed).is_none() {
            return true;
        }
        let profile = self.profile.clone();
        let visible_owned = visible.clone();
        let changed_owned = changed.clone();
        if data_engine::edit_state(&self.cx, move |state| {
            merged_state(state, &profile, &visible_owned, &changed_owned)
        }) {
            return true;
        }
        let after = self.cx.host.state();
        let current = after
            .reading_list_of(&self.profile)
            .map(|list| list.as_ref().clone())
            .unwrap_or_default();
        apply_to_list(&current, visible, changed).is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync_engine::adapters::data_engine::fake;
    use crate::sync_engine::adapters::tests_support::{MemoryTransport, run_cycle};
    use ardia_state::sync_engine::scope::ScopeState;

    fn state_with(items: Vec<ReadingListItem>) -> BrowserState {
        let mut state = BrowserState::default();
        let profile = ProfileId::default_profile();
        let engine = state.engine_profile(&profile);
        Arc::make_mut(&mut state.reading_list)
            .insert(engine, Arc::new(ReadingList::from_items(items)));
        state
    }

    #[test]
    fn extracts_and_applies_wire_compatible_reading_list_records() {
        let mut list = ReadingList::new();
        list.save("https://read.example/essay", "Essay", 1_000, None);
        list.save("https://read.example/done", "Done", 2_000, Some(3_000));

        let extracted = extract_values(&list);
        assert_eq!(
            extracted.get("rl:https://read.example/essay"),
            Some(&json!({ "t": "Essay", "a": 1_000, "r": null }))
        );
        assert_eq!(
            extracted.get("rl:https://read.example/done"),
            Some(&json!({ "t": "Done", "a": 2_000, "r": 3_000 }))
        );

        let mut visible = extracted;
        visible.shift_remove("rl:https://read.example/essay");
        visible.insert(
            "rl:https://read.example/from-phone".into(),
            json!({ "t": "From Phone", "a": 4_000, "r": null }),
        );
        let mut changed = IndexSet::new();
        changed.insert("rl:https://read.example/essay".into());
        changed.insert("rl:https://read.example/from-phone".into());

        let updated = apply_to_list(&list, &visible, &changed).expect("applied");
        assert!(!updated.contains("https://read.example/essay"));
        assert_eq!(
            updated
                .get("https://read.example/from-phone")
                .map(|i| i.title.as_str()),
            Some("From Phone")
        );
        assert_eq!(
            updated
                .get("https://read.example/done")
                .and_then(|i| i.read_at),
            Some(3_000)
        );
    }

    #[test]
    fn desktop_sync_round_trips_reading_list_between_two_devices() {
        let now = ardia_state::store::now_ms();
        let profile = ProfileId::default_profile();
        let transport = MemoryTransport::default();
        let (a, _) = fake::context(
            state_with(vec![ReadingListItem {
                url: "https://sync.example/article".into(),
                title: "Synced Article".into(),
                added_at: now - 5_000,
                read_at: None,
            }]),
            "AAAA",
        );
        let (b, _) = fake::context(state_with(Vec::new()), "BBBB");
        let mut sa = ScopeState::default();
        let mut sb = ScopeState::default();

        run_cycle(
            &transport,
            "p:default",
            &mut sa,
            "AAAA",
            vec![adapter(&a, &profile)],
        );
        run_cycle(
            &transport,
            "p:default",
            &mut sb,
            "BBBB",
            vec![adapter(&b, &profile)],
        );

        let pulled = b
            .host
            .state()
            .reading_list_of(&profile)
            .cloned()
            .expect("synced reading list");
        let item = pulled
            .get("https://sync.example/article")
            .expect("pulled item");
        assert_eq!(item.title, "Synced Article");
        assert_eq!(item.read_at, None);

        b.host
            .store()
            .dispatch(ardia_state::Action::SetReadingListRead {
                profile: profile.clone(),
                url: "https://sync.example/article".into(),
                read_at: Some(now),
            })
            .unwrap();

        run_cycle(
            &transport,
            "p:default",
            &mut sb,
            "BBBB",
            vec![adapter(&b, &profile)],
        );
        run_cycle(
            &transport,
            "p:default",
            &mut sa,
            "AAAA",
            vec![adapter(&a, &profile)],
        );

        let back = a
            .host
            .state()
            .reading_list_of(&profile)
            .cloned()
            .expect("synced back");
        assert_eq!(
            back.get("https://sync.example/article")
                .and_then(|i| i.read_at),
            Some(now)
        );
    }

    #[test]
    fn oversized_remote_urls_and_cap_evicted_records_are_not_deleted_on_sync() {
        let now = ardia_state::store::now_ms();
        let profile = ProfileId::default_profile();
        let transport = MemoryTransport::default();
        let long_url = format!(
            "https://long.example/{}",
            "a".repeat(ardia_state::reading_list::MAX_URL_CHARS)
        );
        let long_key = format!("{READING_LIST}{long_url}");
        let old_key = format!("{READING_LIST}https://cap.example/older");
        transport.inject_at(
            "p:default",
            "PHONE",
            now - 10_000,
            vec![
                (
                    long_key.as_str(),
                    json!({ "t": "Too Long", "a": now - 10_000, "r": null }),
                ),
                (old_key.as_str(), json!({ "t": "Older", "a": 1, "r": null })),
            ],
        );

        let full_items: Vec<ReadingListItem> = (0..MAX_READING_LIST_ITEMS)
            .map(|i| ReadingListItem {
                url: format!("https://cap.example/{i}"),
                title: format!("Item {i}"),
                added_at: 100 + i as i64,
                read_at: None,
            })
            .collect();
        let (a, _) = fake::context(state_with(full_items), "AAAA");
        let mut sa = ScopeState::default();

        run_cycle(
            &transport,
            "p:default",
            &mut sa,
            "AAAA",
            vec![adapter(&a, &profile)],
        );
        run_cycle(
            &transport,
            "p:default",
            &mut sa,
            "AAAA",
            vec![adapter(&a, &profile)],
        );

        assert!(sa.records.get(&long_key).is_some_and(|r| !r.v.is_null()));
        assert!(sa.records.get(&old_key).is_some_and(|r| !r.v.is_null()));
    }

    #[test]
    fn data_sharing_profiles_do_not_register_a_duplicate_reading_list_adapter() {
        let mut state = BrowserState::default();
        let owner = ProfileId::default_profile();
        let shared = ProfileId::new("shared-profile");
        let mut owner_profile = ardia_state::profiles::Profile::new(
            owner.clone(),
            "Personal",
            ardia_theme::ProfileColor::Blue,
            0,
        );
        owner_profile.data_id = None;
        let mut shared_profile = ardia_state::profiles::Profile::new(
            shared.clone(),
            "Shared",
            ardia_theme::ProfileColor::Blue,
            1,
        );
        shared_profile.data_id = Some(owner.to_string());
        Arc::make_mut(&mut state.profiles).insert(owner.clone(), Arc::new(owner_profile));
        Arc::make_mut(&mut state.profiles).insert(shared.clone(), Arc::new(shared_profile));

        let (cx, _) = fake::context(state, "AAAA");
        assert!(
            crate::sync_engine::adapters::profile_adapters(&cx, &owner, false, false)
                .iter()
                .any(|a| a.prefix() == READING_LIST)
        );
        assert!(
            !crate::sync_engine::adapters::profile_adapters(&cx, &shared, false, false)
                .iter()
                .any(|a| a.prefix() == READING_LIST)
        );
    }
}
