use super::*;
use crate::spaces::LegacyLinks;
use serde_json::json;
use state::{
    Action,
    profile_circles::{Destination, data_of, has_profile, independent_id},
};
use std::collections::HashSet;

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
    pub(crate) fn sync_independent_profiles(
        &self,
        inner: &mut crate::Inner,
        vault: &crate::SyncFolder,
        cx: &CycleContext,
        force_passwords: bool,
    ) -> Result<u64, crate::TransportError> {
        let state = cx.view.state();
        if !state.settings.spaces_enabled {
            return Ok(0);
        }
        let mut pending = 0;
        let links = cx.doc.lock().profiles.clone();
        let mut synced = IndexSet::new();
        for (id, link) in &links {
            let Some(space) = state.profiles.get(id.as_str()) else {
                continue;
            };
            let owner = space.data_key();
            if !active(link) || !cx.view.member(&space.id) || !synced.insert(owner) {
                continue;
            }
            let scope = if independent_id(owner) {
                crate::profile_scope(owner)
            } else if !state.profiles.contains_key(owner)
                && let Some(original) = links.get(owner).filter(|link| active(link))
            {
                crate::profile_scope(&original.sync_id)
            } else {
                continue;
            };
            let mut list = refreshing(
                cx,
                Some(&space.id),
                data_adapters(cx, &space.id, force_passwords),
            );
            pending += self.sync_one(
                inner,
                &scope,
                vault,
                &cx.device_id,
                &mut list,
                Some(&cx.view),
            )?;
            if cx.types_synced("extensions") && !inner.scopes[&scope].waits_for_lost_files() {
                let visible = inner.scopes[&scope].visible(extensions::EXTENSION);
                extensions::reconcile(cx, &space.id, &visible);
                cx.view.refresh();
            }
        }
        Ok(pending)
    }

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
                && !row.v.is_null()
            {
                if !supported(key, &row.v) {
                    return Err(crate::TransportError::Failed(
                        "Sync paused. Update Ardia to read this Spaces configuration.".into(),
                    ));
                }
                configured.insert(id.to_owned());
            }
        }
        Ok(pending)
    }
}

struct ProfileConfig(CycleContext);

pub(crate) fn active(link: &state::sync::ProfileLink) -> bool {
    link.enabled && link.extra.get("retire") != Some(&Value::Bool(true))
}

fn valid_id(id: &str) -> bool {
    state::sync_engine::sync_core::is_tag(id)
        || (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        || independent_id(id)
}

pub(crate) fn owner_of(row: &Value) -> Option<&str> {
    row["owner"]
        .as_str()
        .filter(|id| row["version"] == 1 && valid_id(id))
}

fn supported(key: &str, row: &Value) -> bool {
    supported_id(record_id(PREFIX, key), row)
}

pub(crate) fn supported_id(id: &str, row: &Value) -> bool {
    valid_id(id)
        && owner_of(row).is_some_and(|owner| {
            if independent_id(id) {
                id == owner
            } else {
                matches!(row["topApps"].as_str(), Some("none" | "profile" | "all"))
            }
        })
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
        if !state.settings.spaces_enabled
            || !self.0.host.state().settings.spaces_enabled
            || cx.state().records.iter().any(|(key, row)| {
                key.starts_with(PREFIX) && !row.v.is_null() && !supported(key, &row.v)
            })
        {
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
            let target = if independent_id(owner) {
                let data_key = format!("{PREFIX}{owner}");
                if !cx.state().unapplied.contains(&data_key)
                    && (cx.remote(&data_key).is_none() || cx.base_json(&data_key).is_some())
                {
                    values.insert(data_key, json!({
                        "version":1, "owner":owner, "name":state.settings.local_profile_names.get(owner),
                        "icon":state.settings.local_profile_icons.get(owner)
                    }));
                }
                owner
            } else if let Some(link) = links.get(owner).filter(|l| active(l)) {
                &link.sync_id
            } else {
                continue;
            };
            values.insert(
                key,
                json!({
                    "version":1, "owner":target,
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
        if records.held() || visible.iter().any(|(key, row)| !supported(key, row)) {
            return false;
        }
        if !host.state().settings.spaces_enabled {
            return false;
        }
        let links = self.0.doc.lock().profiles.clone();
        let local: HashMap<_, _> = links
            .iter()
            .filter(|(_, link)| active(link))
            .map(|(id, link)| (link.sync_id.as_str(), id.as_str()))
            .collect();
        let resolve = |id: &str| {
            local
                .get(id)
                .copied()
                .or_else(|| independent_id(id).then_some(id))
                .map(ProfileId::new)
        };
        let mut updates = Vec::new();
        for key in changed {
            let Some(owner) = visible.get(key).and_then(owner_of) else {
                continue;
            };
            match (resolve(record_id(PREFIX, key)), resolve(owner)) {
                (Some(id), Some(target)) => updates.push((id, target, &visible[key], key)),
                _ => records.defer(key),
            }
        }
        for (id, target, row, key) in &updates {
            let state = host.state();
            if independent_id(record_id(PREFIX, key)) {
                continue;
            }
            if data_of(&state, id) != Some(target.as_str()) {
                let destination =
                    if independent_id(target.as_str()) && !has_profile(&state, target.as_str()) {
                        Destination::Synced
                    } else {
                        Destination::Existing
                    };
                let action = Action::MoveSpace(id.clone(), destination(target.clone()));
                if records.held()
                    || host.dispatch_started_by_sync(action).is_err()
                    || data_of(&host.state(), id) != Some(target.as_str())
                {
                    records.defer(key);
                    continue;
                }
            }
            if let Some(mode @ ("none" | "profile" | "all")) = row["topApps"].as_str()
                && let Some(p) = state.profiles.get(id)
                && p.top_apps_mode() != mode
                && host
                    .dispatch_started_by_sync(Action::UpdateProfile {
                        profile: id.clone(),
                        patch: state::ProfilePatch::top_apps(mode),
                    })
                    .is_err()
            {
                records.defer(key);
            }
        }
        host.update_state(|state| {
            if !state.settings.spaces_enabled || records.held() {
                return (None, false);
            }
            let mut next = state.clone();
            let settings = Arc::make_mut(&mut next.settings);
            for (id, _, row, key) in &updates {
                if !has_profile(state, id.as_str()) {
                    if independent_id(record_id(PREFIX, key)) {
                        records.defer(key);
                    }
                    continue;
                }
                for (field, map) in [
                    ("name", &mut settings.local_profile_names),
                    ("icon", &mut settings.local_profile_icons),
                ] {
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
            ((next.settings != state.settings).then_some(next), true)
        }) == Some(true)
    }
}

pub(crate) fn legacy_groups(
    scope: &crate::ScopeState,
    doc: &SyncDoc,
    state: &state::BrowserState,
) -> Option<IndexMap<String, String>> {
    let mut owners = IndexMap::new();
    for (key, row) in scope.visible(PREFIX) {
        if !supported(&key, &row) {
            return None;
        }
        let id = record_id(PREFIX, &key);
        if !independent_id(id) {
            owners.insert(id.to_owned(), owner_of(&row)?.to_owned());
        }
    }
    let all = &doc.profiles;
    for (id, link) in all {
        if active(link)
            && let Some(space) = state.profiles.get(id.as_str())
        {
            let key = space.data_key();
            if let Some(target) = all
                .get(key)
                .filter(|l| active(l))
                .map(|l| l.sync_id.as_str())
                .or_else(|| independent_id(key).then_some(key))
            {
                let base = scope.base_value(&format!("{PREFIX}{}", link.sync_id));
                if !owners.contains_key(&link.sync_id)
                    || base
                        .as_ref()
                        .and_then(owner_of)
                        .is_some_and(|old| old != target)
                {
                    owners.insert(link.sync_id.clone(), target.to_owned());
                }
            }
        }
    }
    Some(owners)
}

pub(crate) fn apply_legacy_links<'a>(
    host: &SyncHost,
    doc: &SyncDoc,
    links: impl Iterator<Item = (&'a str, &'a str)>,
    retained: &Value,
    held: impl Fn() -> bool,
) -> bool {
    let state = host.state();
    let linked = |key| crate::links::linked_profile_id(doc, &state, key);
    let owners: HashMap<_, _> = retained
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| independent_id(key))
        .filter_map(|(key, sid)| Some((sid.as_str()?, key.as_str())))
        .collect();
    let mut local: Vec<_> = links
        .filter_map(|(id, owner)| {
            let key = owners.get(id).copied();
            let with = if key.is_some() { id } else { owner };
            Some((
                linked(id)?,
                linked(with)?,
                key.filter(|k| has_profile(&state, k)),
            ))
        })
        .collect();
    local.sort_by_key(|(id, owner, key)| (id != owner, key.is_none()));
    type Link<'k> = (ProfileId, ProfileId, Option<&'k str>);
    let matches = |state: &BrowserState, (profile, with, retained_key): &Link<'_>| {
        let Some(key) = data_of(state, profile) else {
            return false;
        };
        if profile != with {
            return Some(key) == data_of(state, with);
        }
        if let Some(target) = retained_key {
            return key == *target;
        }
        if key == profile.as_str() {
            return true;
        }
        if state.profiles.get(key).is_some_and(|p| p.data_id.is_none())
            || (independent_id(key) && !retained.is_null())
        {
            return false;
        }
        !local.iter().any(|(other, owner, _)| {
            other == owner && other != profile && data_of(state, other) == Some(key)
        })
    };
    for pair @ (profile, with, retained_key) in &local {
        let state = host.state();
        if held() || state.settings.spaces_enabled {
            return false;
        }
        if !matches(&state, pair) {
            let target = if let Some(key) = retained_key {
                let Some(id) = state::profile_circles::representative(&state, key) else {
                    return false;
                };
                id
            } else {
                with.clone()
            };
            let action = Action::ShareProfileData {
                profile: profile.clone(),
                with: target,
            };
            if host.dispatch_started_by_sync(action).is_err() {
                return false;
            }
        }
    }
    let state = host.state();
    !state.settings.spaces_enabled && !held() && local.iter().all(|pair| matches(&state, pair))
}

pub struct SharedDataAdapter {
    pub(super) cx: CycleContext,
    pub(super) links: LegacyLinks,
}

impl SharedDataAdapter {
    pub fn new(cx: &CycleContext) -> Self {
        SharedDataAdapter {
            cx: cx.clone(),
            links: LegacyLinks::Unchanged,
        }
    }
}

impl Adapter for SharedDataAdapter {
    fn prefix(&self) -> &str {
        SHARE
    }

    fn adopt_remote_on_join(&self) -> bool {
        true
    }

    fn publish_after_pull(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.state();
        if matches!(self.links, LegacyLinks::Adopt(_)) {
            return None;
        }
        let mut values = IndexMap::new();
        let mut mine = HashSet::new();
        if let LegacyLinks::Publish(owners) = &self.links {
            for (id, rep) in owners {
                let key = format!("{SHARE}{id}");
                if rep != id {
                    values.insert(key, json!({"o":rep}));
                } else if cx.known(&key) {
                    mine.insert(key);
                }
            }
            return Some(app::profile_extraction(values, &self.cx, cx, mine));
        }
        let doc = self.cx.doc.lock();
        let all = &doc.profiles;
        for (id, link) in all {
            let space = ProfileId::new(id.as_str());
            if !active(link) || !state.profiles.contains_key(&space) {
                continue;
            }
            let key = format!("{SHARE}{}", link.sync_id);
            if self.cx.configured.contains(&link.sync_id) {
                continue;
            }
            let Some(owner) = state.profiles[&space].data_id.as_ref() else {
                continue;
            };
            if independent_id(owner)
                && cx.remote(&key).is_some_and(|v| !v.is_null())
                && crate::spaces::retains(&doc, owner, &link.sync_id)
            {
                mine.insert(key);
            } else if let Some(target) = all.get(owner)
                && state
                    .profiles
                    .get(owner.as_str())
                    .is_some_and(|p| p.data_id.is_none())
                && !state::profile_circles::owns_shared_data(&state, &space)
                && cx.remote(&key).is_none_or(Value::is_null)
            {
                values.insert(key, json!({ "o": target.sync_id }));
            }
        }
        Some(app::profile_extraction(values, &self.cx, cx, mine))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let LegacyLinks::Adopt(retained) = &self.links else {
            return true;
        };
        let doc = self.cx.doc.lock().clone();
        let links = changed.iter().filter_map(|key| {
            let id = record_id(SHARE, key);
            let owner = match visible.get(key) {
                Some(row) => row["o"].as_str()?,
                None => id,
            };
            Some((id, owner))
        });
        apply_legacy_links(&self.cx.host, &doc, links, retained, || records.held())
    }
}
