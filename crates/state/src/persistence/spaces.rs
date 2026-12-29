use super::session::object;
use crate::{BrowserState, ProfileId, profile_circles::local_name};
use serde::ser::SerializeMap;
use serde_json::{Map, Value, json};

pub(crate) const VERSION: u64 = 13;

pub(crate) fn write<S: SerializeMap>(state: &BrowserState, out: &mut S) -> Result<(), S::Error> {
    let mut profiles = Map::new();
    let mut spaces = Map::new();
    let mut add = |key: &str, containers: &[crate::profiles::Container]| {
        profiles.entry(key).or_insert_with(|| {
            json!({
                "id":key, "name":local_name(state, key),
                "icon":state.settings.local_profile_icons.get(key), "containers":containers
            })
        });
    };
    for space in state.profiles.values().filter(|p| !p.id.is_incognito()) {
        let owner = space.data_key();
        add(owner, &space.containers);
        let mut row = json!(space);
        row.as_object_mut().unwrap().shift_remove("containers");
        row["dataId"] = owner.into();
        spaces.insert(space.id.to_string(), row);
    }
    for (key, list) in &state.persisted.unassigned_profiles {
        add(key, list);
    }
    let mut settings = state.settings.to_value();
    if let Some(fields) = settings.as_object_mut() {
        fields.shift_remove("localProfileNames");
        fields.shift_remove("localProfileIcons");
    }
    out.serialize_entry("profiles", &profiles)?;
    out.serialize_entry("spaces", &spaces)?;
    out.serialize_entry("settings", &settings)
}

pub(super) fn valid(doc: &Map<String, Value>) -> bool {
    let (Some(spaces), Some(profiles)) = (
        doc.get("spaces").and_then(Value::as_object),
        doc.get("profiles").and_then(Value::as_object),
    ) else {
        return false;
    };
    let safe = |key: &str| {
        !key.is_empty()
            && !ProfileId::new(key).is_incognito()
            && crate::downloads::saved_profile_folder(key).is_some()
    };
    !spaces.is_empty()
        && profiles.iter().all(|(key, row)| {
            safe(key)
                && row["id"] == *key
                && row["containers"].is_array()
                && row["name"].is_string()
        })
        && spaces.iter().all(|(id, row)| {
            safe(id)
                && row["id"] == *id
                && row["dataId"]
                    .as_str()
                    .is_some_and(|key| profiles.contains_key(key))
        })
}

pub(super) fn unpack(doc: &mut Map<String, Value>) {
    let mut spaces = object(doc, "spaces");
    let profiles = object(doc, "profiles");
    let mut settings = object(doc, "settings");
    let mut unused = Map::new();
    let mut names = Map::new();
    let mut icons = Map::new();
    for (key, owner) in &profiles {
        names.insert(key.clone(), owner["name"].clone());
        if owner["icon"].is_string() {
            icons.insert(key.clone(), owner["icon"].clone());
        }
        unused.insert(key.clone(), owner["containers"].clone());
    }
    for (id, space) in &mut spaces {
        let Some(owner) = space["dataId"].as_str() else {
            continue;
        };
        let Some(row) = profiles.get(owner) else {
            continue;
        };
        unused.shift_remove(owner);
        if id == owner {
            space.as_object_mut().unwrap().shift_remove("dataId");
        }
        space["containers"] = row["containers"].clone();
    }
    settings.insert("localProfileNames".into(), names.into());
    settings.insert("localProfileIcons".into(), icons.into());
    settings.insert("spacesEnabled".into(), true.into());
    doc.insert("settings".into(), settings.into());
    doc.insert("unassignedProfiles".into(), unused.into());
    doc.insert("profiles".into(), spaces.into());
}
