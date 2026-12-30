use serde_json::Value;
use state::{ProfileId, sync::SyncDoc};

pub const RETIRE: &str = "retire";
pub const TABS_RETIRE: &str = "tabsRetire";

fn deleted_key(profile: &ProfileId) -> String {
    format!("deletedProfile:{}", profile.as_str())
}

pub(super) fn unlink_deleted_profile(doc: &mut SyncDoc, profile: &ProfileId) {
    doc.profiles.shift_remove(profile.as_str());
    doc.extra.insert(deleted_key(profile), Value::Bool(true));
}

pub(super) fn restored_profile_enabled(doc: &SyncDoc, profile: &ProfileId) -> Option<bool> {
    doc.extra
        .get(&deleted_key(profile))
        .map(|deleted| deleted == &Value::Bool(false))
}

pub(super) fn begin_profile_link(doc: &mut SyncDoc, profile: &ProfileId) -> bool {
    match restored_profile_enabled(doc, profile) {
        Some(false) => false,
        Some(true) => {
            doc.extra.shift_remove(&deleted_key(profile));
            true
        }
        None => true,
    }
}

pub fn mark_profile_synced(doc: &mut SyncDoc, profile: &ProfileId, on: bool) -> bool {
    let Some(link) = doc.profiles.get_mut(profile.as_str()) else {
        let Some(deleted) = doc.extra.get_mut(&deleted_key(profile)) else {
            return false;
        };
        *deleted = Value::Bool(!on);
        return true;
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
