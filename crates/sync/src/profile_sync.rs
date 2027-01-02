use serde_json::Value;
use state::{BrowserState, ProfileId, sync::SyncDoc};

pub const RETIRE: &str = "retire";
pub const TABS_RETIRE: &str = "tabsRetire";

fn deleted_key(profile: &str) -> String {
    format!("deletedProfile:{profile}")
}

pub fn note_deleted(doc: &mut SyncDoc, profile: &str) -> bool {
    let deleted = Value::Bool(true);
    doc.extra.insert(deleted_key(profile), deleted.clone()) != Some(deleted)
}

pub fn turned_on_after_deletion(doc: &SyncDoc, profile: &str) -> Option<bool> {
    let deleted = doc.extra.get(&deleted_key(profile))?;
    Some(deleted == &Value::Bool(false))
}

pub fn claim_link(doc: &mut SyncDoc, profile: &str) -> bool {
    if turned_on_after_deletion(doc, profile) == Some(false) {
        return false;
    }
    doc.extra.shift_remove(&deleted_key(profile));
    true
}

pub fn finish_retirement(doc: &mut SyncDoc, state: &BrowserState, profile: &str) -> bool {
    let (enabled, retired) = doc
        .profiles
        .get_mut(profile)
        .map_or((false, false), |link| {
            let retired = link.extra.shift_remove(RETIRE) == Some(Value::Bool(true));
            (link.enabled, retired)
        });
    let deleted = enabled && retired;
    if state.profiles.contains_key(&ProfileId::new(profile)) && !deleted {
        return false;
    }
    doc.profiles.shift_remove(profile);
    if retired {
        note_deleted(doc, profile);
    }
    true
}

pub fn can_choose(doc: &SyncDoc, profile: &ProfileId) -> bool {
    doc.profiles.contains_key(profile.as_str())
        || turned_on_after_deletion(doc, profile.as_str()).is_some()
}

pub fn mark_profile_synced(doc: &mut SyncDoc, profile: &ProfileId, on: bool) -> bool {
    let Some(link) = doc.profiles.get_mut(profile.as_str()) else {
        let Some(deleted) = doc.extra.get_mut(&deleted_key(profile.as_str())) else {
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
