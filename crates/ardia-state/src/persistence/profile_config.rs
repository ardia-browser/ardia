use super::{DataDir, Limits, PersistError, session::SessionData, written::Written};
use crate::{
    BrowserState, ProfileId, profile_circles,
    profiles::{Container, Profile},
    settings::Settings,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub(crate) const FILE: &str = "profiles.json";

enum Stored {
    Missing,
    Damaged,
    Newer,
    Current(Config),
}

#[derive(Serialize, Deserialize)]
struct Config {
    version: u32,
    profiles: BTreeMap<String, Group>,
}

#[derive(Serialize, Deserialize)]
struct Group {
    parent: ProfileId,
    spaces: Vec<ProfileId>,
    name: Option<String>,
    icon: Option<String>,
    #[serde(default)]
    containers: Option<Vec<Container>>,
    #[serde(default)]
    top_apps: BTreeMap<String, String>,
}

pub(super) fn infer_containers(data: &mut SessionData, missing: bool) {
    if !missing {
        return;
    }
    data.settings.containers_enabled = data.profiles.values().any(|p| {
        !p.containers.is_empty() && p.containers != crate::profiles::default_containers(&p.id)
    }) || data.tabs.values().any(|t| t.container_id.is_some())
        || data.closed.snapshots().any(|t| t.container_id.is_some())
        || data
            .parked_pins
            .values()
            .any(|park| park.tabs.iter().any(|t| t.snapshot.container_id.is_some()));
}

pub(crate) fn restore(dir: &DataDir, data: &mut SessionData) {
    if data.settings.spaces_enabled {
        restore_profiles(dir, &mut data.settings, data.profiles.values_mut(), true);
    }
}

pub(crate) fn enable(dir: &DataDir, state: &mut BrowserState) {
    restore_profiles(
        dir,
        Arc::make_mut(&mut state.settings),
        Arc::make_mut(&mut state.profiles)
            .values_mut()
            .map(Arc::make_mut),
        false,
    );
}

fn read(dir: &DataDir) -> Result<Stored, PersistError> {
    let value = match dir.read_json(FILE, Limits::DOCUMENT) {
        Ok(Some(value)) => value,
        Ok(None) => return Ok(Stored::Missing),
        Err(PersistError::Json(_)) => return Ok(Stored::Damaged),
        Err(e) => return Err(e),
    };
    if super::version_field(value.get("version")).is_some_and(|v| v > 1) {
        return Ok(Stored::Newer);
    }
    let Ok(config) = serde_json::from_value::<Config>(value) else {
        return Ok(Stored::Damaged);
    };
    let mut seen = HashSet::new();
    if config.version != 1
        || config
            .profiles
            .values()
            .any(|g| !g.spaces.contains(&g.parent) || g.spaces.iter().any(|id| !seen.insert(id)))
    {
        return Ok(Stored::Damaged);
    }
    Ok(Stored::Current(config))
}

fn restore_profiles<'a>(
    dir: &DataDir,
    settings: &mut Settings,
    profiles: impl Iterator<Item = &'a mut Profile>,
    recover_containers: bool,
) {
    let Ok(Stored::Current(config)) = read(dir) else {
        return;
    };
    let mut spaces: HashMap<_, _> = profiles.map(|p| (p.id.clone(), p)).collect();
    for (key, group) in config.profiles {
        let id = ProfileId::new(&key);
        if id.is_incognito()
            || !spaces.contains_key(&id)
                && !spaces.values().any(|p| p.data_id.as_deref() == Some(&key))
        {
            continue;
        }
        let mut present = false;
        for member in group.spaces {
            let Some(p) = spaces.get_mut(&member) else {
                continue;
            };
            present = true;
            p.data_id = (member != id).then(|| key.clone());
            if recover_containers
                && let Some(saved) = &group.containers
                && p.containers != *saved
            {
                p.containers = crate::profiles::merge_containers(p.containers.iter().chain(saved));
            }
            if let Some(mode) = group.top_apps.get(member.as_str()) {
                p.share_top_apps = mode == "profile";
                p.set_global_top_apps(mode == "all");
            }
        }
        if present {
            for (map, value) in [
                (&mut settings.local_profile_names, group.name),
                (&mut settings.local_profile_icons, group.icon),
            ] {
                if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                    map.insert(key.clone(), value);
                } else {
                    map.shift_remove(&key);
                }
            }
        }
    }
}

pub(crate) fn save(
    dir: &DataDir,
    state: &BrowserState,
    written: &mut Written,
    now: crate::model::Millis,
) -> Result<(), PersistError> {
    let mut profiles = BTreeMap::new();
    for id in state.profile_order.iter() {
        let Some(key) = profile_circles::data_of(state, id) else {
            continue;
        };
        let group = profiles.entry(key.clone()).or_insert_with(|| Group {
            parent: id.clone(),
            spaces: Vec::new(),
            name: state.settings.local_profile_names.get(&key).cloned(),
            icon: state.settings.local_profile_icons.get(&key).cloned(),
            containers: Some(state.profiles[id].containers.clone()),
            top_apps: BTreeMap::new(),
        });
        let profile = &state.profiles[id];
        let mode = profile.top_apps_mode();
        group.top_apps.insert(id.to_string(), mode.to_owned());
        if id.as_str() == key {
            group.parent = id.clone();
        }
        group.spaces.push(id.clone());
    }
    let bytes = serde_json::to_vec(&Config {
        version: 1,
        profiles,
    })
    .map_err(std::io::Error::other)?;
    if !written.holds(&bytes) {
        match read(dir)? {
            Stored::Newer => return Ok(()),
            Stored::Damaged => {
                dir.keep_aside(FILE, now)?;
            }
            Stored::Missing | Stored::Current(_) => {}
        }
        dir.write_atomic(FILE, &bytes)?;
        written.wrote(&bytes);
    }
    Ok(())
}
