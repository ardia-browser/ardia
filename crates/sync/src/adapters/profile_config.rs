use super::*;
use serde_json::json;
use state::{
    Action,
    profile_circles::{data_of, representative, sharing_profiles},
    settings::SettingsPatch,
};

pub const PREFIX: &str = "pcfg:";
pub const SCOPE: &str = "profiles";

pub(crate) fn adapters(cx: &CycleContext) -> Vec<Box<dyn Adapter>> {
    refreshing(
        cx,
        None,
        vec![from_session(Box::new(ProfileConfig(cx.clone())))],
    )
}

impl crate::SyncEngine {
    pub(crate) fn sync_profile_config(
        &self,
        inner: &mut crate::Inner,
        vault: &crate::SyncFolder,
        cx: &mut CycleContext,
        retiring: bool,
    ) -> Result<u64, crate::TransportError> {
        if retiring || !cx.view.state().settings.spaces_enabled {
            return Ok(0);
        }
        let pending = self.sync_one(
            inner,
            SCOPE,
            vault,
            &cx.device_id,
            &mut adapters(cx),
            Some(&cx.view),
        )?;
        let scope = &inner.scopes[SCOPE];
        let configured = Arc::make_mut(&mut cx.configured);
        configured.clear();
        for (key, row) in &scope.records {
            if let Some(id) = key.strip_prefix(PREFIX)
                && owner_of(&row.v).is_some()
                && !scope.unapplied.contains(key)
            {
                configured.insert(id.to_owned());
            }
        }
        Ok(pending)
    }
}

struct ProfileConfig(CycleContext);

pub(super) fn active(link: &state::sync::ProfileLink) -> bool {
    link.enabled && link.extra.get("retire") != Some(&Value::Bool(true))
}

fn owner_of(row: &Value) -> Option<&str> {
    row["owner"].as_str().filter(|_| row["version"] == 1)
}

impl Adapter for ProfileConfig {
    fn prefix(&self) -> &str {
        PREFIX
    }
    fn adopt_remote_on_join(&self) -> bool {
        true
    }
    fn publish_after_pull(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.0.view.state();
        if !state.settings.spaces_enabled || !self.0.host.state().settings.spaces_enabled {
            return None;
        }
        let links = self.0.doc.lock().profiles.clone();
        let mut values = IndexMap::new();
        for (id, link) in &links {
            if !active(link) {
                continue;
            }
            let key = format!("{PREFIX}{}", link.sync_id);
            if cx.state().unapplied.contains(&key)
                || cx.remote(&key).is_some_and(|v| {
                    !v.is_null() && (v["version"] != 1 || cx.base_json(&key).is_none())
                })
            {
                continue;
            }
            let space = ProfileId::new(id.as_str());
            let Some(profile) = state.profiles.get(&space) else {
                continue;
            };
            let owner = profile.data_key();
            if owner != id
                && state::profile_circles::owns_shared_data(&state, &space)
                && self.0.data_profile(&space).is_none()
            {
                continue;
            }
            let Some(target) = links.get(owner).filter(|l| active(l)) else {
                continue;
            };
            values.insert(
                key,
                json!({
                    "version":1, "owner":target.sync_id,
                    "name":state.settings.local_profile_names.get(id),
                    "icon":state.settings.local_profile_icons.get(id),
                    "topApps":profile.top_apps_mode()
                }),
            );
        }
        let removed = self.0.removed_profile_keys.clone();
        Some(Extraction::of(values).ignoring(move |key| {
            !removed.contains(&format!("{PROFILE}{}", record_id(PREFIX, key)))
        }))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let host = &self.0.host;
        if records.held() || !host.state().settings.spaces_enabled {
            return false;
        }
        let links = self.0.doc.lock().profiles.clone();
        let mut local = HashMap::new();
        for (id, link) in &links {
            if active(link) {
                local.entry(link.sync_id.as_str()).or_insert(id.as_str());
            }
        }
        let mut updates = Vec::new();
        for key in changed {
            let Some(owner) = visible.get(key).and_then(owner_of) else {
                continue;
            };
            match (local.get(record_id(PREFIX, key)), local.get(owner)) {
                (Some(&id), Some(&target)) => {
                    updates.push((ProfileId::new(id), target, &visible[key], key))
                }
                _ => records.defer(key),
            }
        }
        updates.sort_by_key(|(id, target, ..)| id.as_str() != *target);
        let owners: std::collections::HashSet<_> = visible.values().filter_map(owner_of).collect();
        for (id, target, _, key) in &updates {
            let state = host.state();
            let Some(current) = data_of(&state, id) else {
                records.defer(key);
                continue;
            };
            if current == *target {
                continue;
            }
            if let Some(source) = links.get(current)
                && sharing_profiles(&state, id).is_empty()
                && owners.contains(source.sync_id.as_str())
            {
                records.defer(key);
                continue;
            }
            let Some(with) = representative(&state, target) else {
                records.defer(key);
                continue;
            };
            let action = Action::ShareProfileData {
                profile: id.clone(),
                with,
            };
            if !state.settings.spaces_enabled
                || records.held()
                || host.dispatch_started_by_sync(action).is_err()
                || data_of(&host.state(), id) != Some(*target)
            {
                records.defer(key);
            }
        }
        let state = host.state();
        if !state.settings.spaces_enabled || records.held() {
            return false;
        }
        let mut names = state.settings.local_profile_names.clone();
        let mut icons = state.settings.local_profile_icons.clone();
        for (id, _, row, key) in updates {
            if representative(&state, id.as_str()).is_some() {
                for (field, map) in [("name", &mut names), ("icon", &mut icons)] {
                    match row.get(field) {
                        Some(Value::String(text))
                            if !text.trim().is_empty()
                                && text.len() <= 1024
                                && !text.contains(char::is_control) =>
                        {
                            map.insert(id.to_string(), text.clone());
                        }
                        Some(Value::Null) => {
                            map.shift_remove(id.as_str());
                        }
                        _ => {}
                    }
                }
            }
            if let Some(mode @ ("none" | "profile" | "all")) = row["topApps"].as_str()
                && let Some(p) = state.profiles.get(&id)
                && p.top_apps_mode() != mode
                && host
                    .dispatch_started_by_sync(Action::UpdateProfile {
                        profile: id,
                        patch: state::ProfilePatch::top_apps(mode),
                    })
                    .is_err()
            {
                records.defer(key);
            }
        }
        (names == state.settings.local_profile_names && icons == state.settings.local_profile_icons)
            || host
                .dispatch_started_by_sync(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("localProfileNames", names)
                        .set("localProfileIcons", icons),
                    from_sync: false,
                })
                .is_ok()
    }
}
