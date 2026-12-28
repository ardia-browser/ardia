use serde_json::{Map, Value};
use state::BrowserState;
use state::sync::SyncDoc;
use state::sync_api::DeviceKind;
use state::sync_engine::scope::pull_settled;

use super::{
    app_value, being_removed, device_being_removed, linked_profile_id, remote_profile_record,
    retiring_link,
};
use crate::adapters::SHARE;
use crate::{APP_SCOPE, Scopes, summary};

pub(super) fn space_config<'a>(scopes: &'a Scopes, sync_id: &str) -> Option<&'a Value> {
    use crate::adapters::profile_config::{PREFIX, SCOPE};
    let row = &scopes
        .get(SCOPE)?
        .records
        .get(&format!("{PREFIX}{sync_id}"))?
        .v;
    (!row.is_null()).then_some(row)
}

pub(super) fn shared_data_owner(scopes: &Scopes, sync_id: &str) -> Option<String> {
    if let Some(row) = space_config(scopes, sync_id) {
        return crate::adapters::profile_config::owner_of(row)
            .filter(|owner| *owner != sync_id && !state::profile_circles::independent_id(owner))
            .map(str::to_owned);
    }
    let owner = app_value(scopes, &format!("{SHARE}{sync_id}"))?
        .as_object()?
        .get("o")?
        .as_str()?
        .to_owned();
    (owner != sync_id).then_some(owner)
}

fn active_sharer(
    doc: &SyncDoc,
    scopes: &Scopes,
    state: &BrowserState,
    owner: &str,
    sharer: &str,
    devices: &[(String, Value)],
) -> bool {
    if let Some(here) = linked_profile_id(doc, state, sharer)
        && let Some(data) = state.profiles[&here].data_id.as_ref()
        && doc
            .profiles
            .get(data)
            .is_some_and(|link| link.sync_id == owner)
        && !retiring_link(doc, state, owner)
    {
        return true;
    }
    let app = &scopes[APP_SCOPE];
    if !app.joined || !pull_settled(app) {
        return true;
    }
    devices.iter().any(|(id, device)| {
        Some(id) != doc.device_id.as_ref()
            && summary::device_kind_of(Some(device)) == DeviceKind::Mac
            && !device_being_removed(doc, scopes, id)
            && device
                .get("o")
                .and_then(Value::as_array)
                .is_none_or(|order| order.iter().any(|p| p == sharer))
    })
}

pub(super) fn removable_shares(
    doc: &SyncDoc,
    scopes: &Scopes,
    state: &BrowserState,
    sync_id: &str,
) -> Option<Map<String, Value>> {
    let devices = summary::device_records(scopes);
    removable_shares_with(doc, scopes, state, sync_id, &devices)
}

fn removable_shares_with(
    doc: &SyncDoc,
    scopes: &Scopes,
    state: &BrowserState,
    sync_id: &str,
    devices: &[(String, Value)],
) -> Option<Map<String, Value>> {
    let mut stale = Map::new();
    let Some(app) = scopes.get(APP_SCOPE) else {
        return Some(stale);
    };
    for (key, record) in &app.records {
        let Some(sharer) = key.strip_prefix(SHARE) else {
            continue;
        };
        if sharer == sync_id || record.v.get("o").and_then(Value::as_str) != Some(sync_id) {
            continue;
        }
        if remote_profile_record(scopes, sharer).is_some()
            && !being_removed(doc, scopes, state, sharer)
            && active_sharer(doc, scopes, state, sync_id, sharer, devices)
        {
            return None;
        }
        stale.insert(key.clone(), Value::String(record.h.clone()));
    }
    Some(stale)
}

pub fn shares_its_data_with(
    doc: &SyncDoc,
    scopes: &Scopes,
    state: &BrowserState,
    sync_id: &str,
    devices: &[(String, Value)],
) -> bool {
    removable_shares_with(doc, scopes, state, sync_id, devices).is_none()
}
