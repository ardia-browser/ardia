use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use ardia_state::BrowserState;
use ardia_state::sync_engine::IndexMap;
use serde_json::{Value, json};
use url::Url;

use super::hash_of;
use crate::Scopes;
use crate::adapters::pinned::{PIN_TAB, pinned_members};
use crate::host::SyncHost;

pub(crate) const FROM_SYNC: &str = "fileAddressesFromSync";
const MOST_ADDRESSES: usize = 256;

fn place_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok().filter(|u| u.scheme() == "file")?;
    let path: PathBuf = url.to_file_path().ok()?.components().collect();
    Some(hash_of(path.to_string_lossy().to_lowercase().as_bytes()))
}

fn noted(state: &BrowserState) -> BTreeSet<String> {
    let saved = state.persisted.extra.get(FROM_SYNC);
    let places = saved.and_then(Value::as_array).into_iter().flatten();
    places
        .filter_map(|place| place.as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn note_addresses(state: &mut BrowserState, addresses: &[&str]) -> bool {
    let mut places = noted(state);
    let before = places.len();
    for place in addresses.iter().filter_map(|address| place_of(address)) {
        if places.len() < MOST_ADDRESSES {
            places.insert(place);
        }
    }
    if places.len() == before {
        return false;
    }
    Arc::make_mut(&mut state.persisted)
        .extra
        .insert(FROM_SYNC.to_owned(), json!(places));
    true
}

fn pin_addresses(synced: &IndexMap<String, Value>) -> impl Iterator<Item = &str> {
    synced
        .iter()
        .filter(|(key, _)| key.starts_with(PIN_TAB))
        .filter_map(|(_, pin)| pin.get("u").and_then(Value::as_str))
}

pub(crate) fn note_synced_pins(
    before: &BrowserState,
    after: &mut BrowserState,
    synced: &IndexMap<String, Value>,
) -> bool {
    let (were, are) = (pinned_members(before), pinned_members(after));
    let unpinned = before.tabs.iter().filter(|(id, tab)| {
        let kept = after.tabs.get(*id);
        (tab.pin.is_some() || were.contains(*id))
            && kept.is_some_and(|tab| tab.pin.is_none() && !are.contains(*id))
    });
    let addresses: Vec<&str> = pin_addresses(synced)
        .chain(unpinned.flat_map(|(_, tab)| {
            std::iter::once(tab.url.as_str()).chain(tab.pinned_url.as_deref())
        }))
        .collect();
    note_addresses(after, &addresses)
}

pub(crate) fn note_pin_records(host: &SyncHost, scopes: &Scopes, scope: &str) -> bool {
    let Some(synced) = scopes.get(scope) else {
        return true;
    };
    let pins = synced.visible(PIN_TAB);
    let addresses: Vec<&str> = pin_addresses(&pins)
        .filter(|address| place_of(address).is_some())
        .collect();
    let saved = || {
        host.update_state(|state| {
            let mut next = state.clone();
            let new = note_addresses(&mut next, &addresses);
            (new.then_some(next), ())
        })
    };
    addresses.is_empty() || saved().is_some()
}

pub(crate) fn opened_only_here(state: &BrowserState) -> impl Fn(&str) -> bool + use<> {
    let places = noted(state);
    move |address| {
        places.len() < MOST_ADDRESSES
            && place_of(address).is_some_and(|place| !places.contains(&place))
    }
}
