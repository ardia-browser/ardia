use ardia_state::{ProfileId, sync::SyncDoc};
use serde_json::Value;

pub const RETIRE: &str = "retire";
pub const TABS_RETIRE: &str = "tabsRetire";

fn deleted_key(profile: &ProfileId) -> String {
    format!("deletedProfile:{}", profile.as_str())
}

pub(super) fn unlink_deleted_profile(doc: &mut SyncDoc, profile: &ProfileId) {
    doc.profiles.shift_remove(profile.as_str());
    doc.extra.insert(deleted_key(profile), Value::Bool(true));
}

pub(super) fn was_deleted(doc: &SyncDoc, profile: &ProfileId) -> bool {
    doc.extra.contains_key(&deleted_key(profile))
}

pub fn mark_profile_synced(doc: &mut SyncDoc, profile: &ProfileId, on: bool) -> bool {
    let Some(link) = doc.profiles.get_mut(profile.as_str()) else {
        return on && doc.extra.shift_remove(&deleted_key(profile)).is_some();
    };
    link.enabled = on;
    if on {
        link.extra.remove(RETIRE);
    } else {
        link.extra.insert(RETIRE.to_owned(), Value::Bool(true));
    }
    true
}

pub fn mark_open_tabs_synced(doc: &mut SyncDoc, profile: &ProfileId, on: bool) -> bool {
    let enabled = doc.enabled;
    let Some(link) = doc.profiles.get_mut(profile.as_str()) else {
        return false;
    };
    if on {
        link.extra.remove(TABS_RETIRE).is_some()
    } else if enabled {
        link.extra
            .insert(TABS_RETIRE.to_owned(), Value::Bool(true))
            .is_none()
    } else {
        false
    }
}
