use super::{
    DataDir, Limits, PersistError,
    session::{SESSION, SessionData, SessionFiles},
};
use crate::{BrowserState, ProfileId, profiles::Container};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub(crate) const FILE: &str = "profiles.json";

#[derive(Clone, Debug)]
pub(crate) enum Stored {
    Missing,
    Damaged,
    Newer,
    Current(Arc<Config>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Config {
    version: u32,
    profiles: BTreeMap<String, Group>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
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

pub(crate) fn read(dir: &DataDir) -> Result<Stored, PersistError> {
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
    Ok(Stored::Current(Arc::new(config)))
}

impl Config {
    pub(crate) fn restore(&self, state: &mut BrowserState, at_launch: bool) {
        let spaces = Arc::make_mut(&mut state.profiles);
        let settings = Arc::make_mut(&mut state.settings);
        for (key, group) in &self.profiles {
            let id = ProfileId::new(key);
            if id.is_incognito()
                || !spaces.contains_key(&id)
                    && !spaces.values().any(|p| p.data_id.as_deref() == Some(key))
            {
                continue;
            }
            let mut present = false;
            for member in &group.spaces {
                let Some(p) = spaces.get_mut(member).map(Arc::make_mut) else {
                    continue;
                };
                present = true;
                p.data_id = (*member != id).then(|| key.clone());
                if at_launch
                    && let Some(saved) = &group.containers
                    && p.containers != *saved
                {
                    p.containers =
                        crate::profiles::merge_containers(p.containers.iter().chain(saved));
                }
                if let Some(mode) = group.top_apps.get(member.as_str()) {
                    p.share_top_apps = mode == "profile";
                    p.set_global_top_apps(mode == "all");
                }
            }
            if present {
                for (map, value) in [
                    (&mut settings.local_profile_names, group.name.as_ref()),
                    (&mut settings.local_profile_icons, group.icon.as_ref()),
                ] {
                    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                        map.insert(key.clone(), value.clone());
                    } else {
                        map.shift_remove(key);
                    }
                }
            }
        }
    }
}

pub(crate) fn capture(state: &BrowserState) -> Arc<Config> {
    let mut profiles = BTreeMap::new();
    for id in state.profile_order.iter() {
        let Some(profile) = state.profiles.get(id) else {
            continue;
        };
        let key = profile.data_key();
        let group = profiles.entry(key.to_owned()).or_insert_with(|| Group {
            parent: id.clone(),
            spaces: Vec::new(),
            name: state.settings.local_profile_names.get(key).cloned(),
            icon: state.settings.local_profile_icons.get(key).cloned(),
            containers: Some(profile.containers.clone()),
            top_apps: BTreeMap::new(),
        });
        let mode = profile.top_apps_mode();
        group.top_apps.insert(id.to_string(), mode.to_owned());
        if id.as_str() == key {
            group.parent = id.clone();
        }
        group.spaces.push(id.clone());
    }
    Arc::new(Config {
        version: 1,
        profiles,
    })
}

impl SessionFiles {
    pub(crate) fn needs_profiles(&self) -> bool {
        self.target() == SESSION
            && matches!(self.profile_config, Some(Stored::Missing | Stored::Damaged))
    }

    pub(crate) fn save_profiles(
        &mut self,
        state: &BrowserState,
        now: crate::model::Millis,
    ) -> Result<(), PersistError> {
        if self.target() != SESSION {
            return Ok(());
        }
        let config = match &state.paused_spaces {
            Some(paused) => paused.clone(),
            None if state.settings.spaces_enabled => capture(state),
            None => return Ok(()),
        };
        if matches!(&self.profile_config, Some(Stored::Current(saved)) if *saved == config) {
            return Ok(());
        }
        self.profile_config = None;
        let dir = self.dir();
        match read(dir)? {
            Stored::Newer => return Ok(()),
            Stored::Damaged => {
                dir.keep_aside(FILE, now)?;
            }
            Stored::Missing | Stored::Current(_) => {}
        }
        let bytes = serde_json::to_vec(&*config).map_err(std::io::Error::other)?;
        dir.write_atomic(FILE, &bytes)?;
        self.profile_config = Some(Stored::Current(config));
        Ok(())
    }
}
