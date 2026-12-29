use crate::{BrowserState, ProfileId, profiles::Profile};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Existing(ProfileId),
    Synced(ProfileId),
    New(String),
}

impl Destination {
    pub fn available(&self, state: &BrowserState, space: &ProfileId) -> bool {
        state.settings.spaces_enabled
            && state.profiles.contains_key(space)
            && match self {
                Self::Existing(key) => has_profile(state, key.as_str()),
                Self::Synced(key) => {
                    independent_id(key.as_str())
                        && !state.profiles.contains_key(key)
                        && !state
                            .persisted
                            .orphaned_profile_data
                            .iter()
                            .any(|id| id == key.as_str())
                }
                Self::New(name) => !name.trim().is_empty(),
            }
    }

    pub fn changes(&self, state: &BrowserState, space: &ProfileId) -> bool {
        self.available(state, space)
            && match self {
                Self::Existing(key) | Self::Synced(key) => {
                    data_of(state, space) != Some(key.as_str())
                }
                Self::New(_) => true,
            }
    }
}

pub fn data_of<'a>(state: &'a BrowserState, id: &ProfileId) -> Option<&'a str> {
    Some(state.profiles.get(id)?.data_key())
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataGroup {
    pub data_id: String,
    pub profile_ids: Vec<ProfileId>,
}

pub(crate) fn ordered(state: &BrowserState) -> impl Iterator<Item = &Arc<Profile>> {
    state
        .profile_order
        .iter()
        .filter_map(|id| state.profiles.get(id))
}

pub fn data_groups(state: &BrowserState) -> Vec<DataGroup> {
    let mut groups = indexmap::IndexMap::new();
    for p in ordered(state) {
        let key = p.data_key();
        let group = groups.entry(key).or_insert_with(|| DataGroup {
            data_id: key.to_owned(),
            profile_ids: Vec::new(),
        });
        group.profile_ids.push(p.id.clone());
    }
    if state.settings.spaces_enabled {
        for owner in state.persisted.unassigned_profiles.keys() {
            groups.entry(owner).or_insert_with(|| DataGroup {
                data_id: owner.clone(),
                profile_ids: Vec::new(),
            });
        }
    }
    groups.into_values().collect()
}

pub fn representative(state: &BrowserState, owner: &str) -> Option<ProfileId> {
    state
        .profiles
        .get(owner)
        .filter(|p| p.data_key() == owner)
        .or_else(|| ordered(state).find(|p| p.data_key() == owner))
        .map(|p| p.id.clone())
}

pub fn owns_shared_data(state: &BrowserState, id: &ProfileId) -> bool {
    state
        .profiles
        .values()
        .any(|p| p.id != *id && p.data_id.as_deref() == Some(id.as_str()))
}

pub fn can_delete_space(state: &BrowserState, id: &ProfileId) -> bool {
    state.profiles.len() > 1 && state.profiles.contains_key(id)
}

pub fn independent_id(id: &str) -> bool {
    id.strip_prefix("dp-")
        .is_some_and(crate::sync_engine::sync_core::is_tag)
}

pub fn available_profile(state: &BrowserState, owner: &str) -> bool {
    state.settings.spaces_enabled && has_profile(state, owner)
}

pub fn has_profile(state: &BrowserState, owner: &str) -> bool {
    state.persisted.unassigned_profiles.contains_key(owner)
        || representative(state, owner).is_some()
}

pub fn local_name(state: &BrowserState, owner: &str) -> String {
    state
        .settings
        .local_profile_names
        .get(owner)
        .cloned()
        .unwrap_or_else(|| {
            let index = data_groups(state)
                .iter()
                .position(|group| group.data_id == owner)
                .unwrap_or(0);
            format!("Unnamed Profile {}", index + 1)
        })
}

pub fn sharing_profiles(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    shared_with(state, id)
        .into_iter()
        .filter(|other| other != id)
        .collect()
}

pub fn shared_with(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    let Some(profile) = state.profiles.get(id) else {
        return vec![id.clone()];
    };
    spaces_for(state, profile.data_key())
}

pub fn spaces_for(state: &BrowserState, owner: &str) -> Vec<ProfileId> {
    ordered(state)
        .filter(|p| p.data_key() == owner)
        .map(|p| p.id.clone())
        .collect()
}

pub fn data_sharing_profile_ids(state: &BrowserState) -> Vec<ProfileId> {
    let mut counts = std::collections::HashMap::new();
    for p in ordered(state) {
        *counts.entry(p.data_key()).or_insert(0) += 1;
    }
    ordered(state)
        .filter(|p| counts[p.data_key()] > 1)
        .map(|p| p.id.clone())
        .collect()
}

pub fn top_app_siblings(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    state
        .profile_order
        .iter()
        .filter(|other| crate::pin_share::top_apps_shared(state, id, other))
        .cloned()
        .collect()
}

pub fn list_of(names: &[String], joiner: &str) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} {joiner} {b}"),
        [rest @ .., last] => format!("{}, {joiner} {last}", rest.join(", ")),
    }
}

pub fn top_apps_description(state: &BrowserState, id: &ProfileId) -> String {
    let name_of = |profile: &ProfileId| state.profiles[profile].name.clone();
    let own = !state.profiles.get(id).is_some_and(|p| p.share_top_apps);
    if own {
        return "Keeps its own Top Apps.".to_owned();
    }
    let siblings: Vec<String> = top_app_siblings(state, id).iter().map(name_of).collect();
    if !siblings.is_empty() {
        return format!(
            "Same Top Apps as {}, one live page each.",
            list_of(&siblings, "and")
        );
    }
    let others: Vec<String> = sharing_profiles(state, id).iter().map(name_of).collect();
    format!("Shares once {} does.", list_of(&others, "or"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::ProfilePatch;
    const FILE: &str = "profiles.json";
    use crate::persistence::{DataDir, session::SESSION};
    use crate::{Action, BrowserStore, IdGen, settings::SettingsPatch};
    use serde_json::json;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    fn open(dir: &DataDir) -> BrowserStore {
        BrowserStore::open(dir.clone(), Default::default())
            .unwrap()
            .0
    }

    fn session(state: &BrowserState) -> (tempfile::TempDir, DataDir) {
        let root = tempfile::tempdir().unwrap();
        let dir = DataDir::new(root.path());
        dir.write_atomic(SESSION, state.session_json().as_bytes())
            .unwrap();
        (root, dir)
    }

    fn with_spaces() -> (tempfile::TempDir, DataDir, BrowserStore) {
        let root = tempfile::tempdir().unwrap();
        let dir = DataDir::new(root.path());
        let store = open(&dir);
        spaces(&store, true);
        (root, dir, store)
    }

    fn act(store: &BrowserStore, action: Action) -> crate::Outcome {
        store.dispatch(action).unwrap()
    }

    fn restart(dir: &DataDir, store: BrowserStore) -> BrowserStore {
        assert!(store.flush(WAIT));
        drop(store);
        open(dir)
    }

    fn setting(key: &str, value: impl serde::Serialize) -> Action {
        Action::UpdateSettings {
            patch: SettingsPatch::new().set(key, value),
            from_sync: false,
        }
    }

    fn spaces(store: &BrowserStore, enabled: bool) {
        act(store, setting("spacesEnabled", enabled));
        assert!(store.flush(WAIT));
    }

    fn create_profile(store: &BrowserStore, name: &str) -> ProfileId {
        let action = Action::CreateProfile {
            name: name.into(),
            color: None,
            icon: None,
        };
        act(store, action).profile.unwrap()
    }

    fn open_tab(
        store: &BrowserStore,
        profile: &ProfileId,
        container: Option<crate::ContainerId>,
    ) -> crate::TabId {
        let action = Action::OpenInContainer {
            profile: profile.clone(),
            container,
            window: None,
            url: Some("https://school.example/".into()),
            new_window: false,
        };
        act(store, action).tab.unwrap()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn lists_read_like_the_old_list_of() {
        assert_eq!(list_of(&names(&["A"]), "and"), "A");
        assert_eq!(list_of(&names(&["A", "B"]), "and"), "A and B");
        assert_eq!(list_of(&names(&["A", "B", "C"]), "or"), "A, B, or C");
    }

    fn three_profiles() -> (BrowserState, ProfileId, ProfileId, ProfileId) {
        let mut state = BrowserState::default();
        let ids = ["work", "side", "home"].map(ProfileId::new);
        let profiles = Arc::make_mut(&mut state.profiles);
        for (id, name) in ids.iter().zip(["Work", "Side", "Home"]) {
            let mut p = Profile::new(id.clone(), name, theme::ProfileColor::Plum, 0);
            p.data_id = (id == &ids[1]).then(|| ids[0].to_string());
            profiles.insert(id.clone(), Arc::new(p));
        }
        state.profile_order = Arc::new(ids.to_vec());
        let [work, side, home] = ids;
        (state, work, side, home)
    }

    #[test]
    fn spaces_use_local_names_and_leave_sync_keys_alone() {
        let (mut state, work, side, home) = three_profiles();
        assert!(!state.settings.spaces_enabled);
        for key in [
            "spacesEnabled",
            "containersEnabled",
            "localProfileNames",
            "localProfileIcons",
        ] {
            let info = crate::settings::Settings::info(key).unwrap();
            assert!(!info.synced && !info.config_file);
        }
        assert!(owns_shared_data(&state, &work));
        assert!(!owns_shared_data(&state, &side));
        assert!(can_delete_space(&state, &work));
        assert!(can_delete_space(&state, &side));
        assert!(can_delete_space(&state, &home));
        let settings = Arc::make_mut(&mut state.settings);
        settings
            .local_profile_names
            .insert("work".into(), "Personal".into());
        assert_eq!(
            local_name(&state, data_of(&state, &side).unwrap()),
            "Personal"
        );
        assert_eq!(local_name(&state, home.as_str()), "Unnamed Profile 2");
        assert_eq!(state.profiles[&work].name, "Work");
    }

    #[test]
    fn spaces_round_trip_uses_two_tables_and_restores_legacy_links() {
        let (mut initial, work, side, home) = three_profiles();
        initial.profile_order = Arc::new(vec![home, side.clone(), work.clone()]);
        let (_root, dir) = session(&initial);
        let store = open(&dir);
        let tab = open_tab(&store, &side, None);
        spaces(&store, true);
        let state = store.snapshot();
        let saved = state.to_session_value();
        assert_eq!(saved["spaces"].as_object().unwrap().len(), 3);
        assert_eq!(saved["profiles"].as_object().unwrap().len(), 2);
        assert_eq!(saved["profiles"]["home"]["name"], "Unnamed Profile 1");
        assert_eq!(saved["profiles"]["work"]["name"], "Unnamed Profile 2");
        assert_eq!(saved["spaces"]["side"]["dataId"], "work");
        assert_eq!(saved["spaces"]["side"]["name"], "Side");
        let mut decimal = saved.clone();
        decimal["version"] = 13.0.into();
        let bytes = decimal.to_string();
        assert!(crate::persistence::session::usable_session(bytes.as_bytes()).is_ok());
        let (loaded, _) = crate::persistence::session::session_from_doc(
            decimal.as_object().unwrap().clone(),
            Default::default(),
        );
        assert_eq!(loaded.profiles[&side].data_key(), work.as_str());
        let mut broken = saved.clone();
        broken["spaces"]["side"]["dataId"] = "missing".into();
        assert_eq!(
            crate::persistence::session::usable_session(broken.to_string().as_bytes()),
            Err("shape")
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&state.session_json()).unwrap(),
            saved
        );
        let store = restart(&dir, store);
        act(&store, Action::CreateDataProfile("Unused".into()));
        let store = restart(&dir, store);
        spaces(&store, false);
        let state = restart(&dir, store).snapshot();
        let saved = state.to_session_value();
        assert!(saved.get("spaces").is_none());
        assert!(saved.get("unassignedProfiles").is_none());
        assert_eq!(saved["version"], 11);
        assert_eq!(saved["profiles"]["side"]["dataId"], "work");
        assert_eq!(state.profiles.len(), 4);
        assert_eq!(state.tabs[&tab].profile_id, side);
        assert_eq!(state.engine_profile(&side), state.engine_profile(&work));
        assert_eq!(
            state.profiles[state.profile_order.last().unwrap()].name,
            "Unused"
        );
    }

    #[test]
    fn moving_the_only_space_creates_no_placeholder_and_keeps_both_profiles() {
        let (_root, dir, store) = with_spaces();
        let id = ProfileId::default_profile();
        let tab = open_tab(&store, &id, None);
        act(
            &store,
            Action::MoveSpace(id.clone(), Destination::New("School".into())),
        );
        let state = restart(&dir, store).snapshot();
        assert_eq!(state.profile_order.as_slice(), std::slice::from_ref(&id));
        assert_eq!(state.tabs[&tab].profile_id, id);
        assert_eq!(data_groups(&state).len(), 2);
        assert_eq!(local_name(&state, state.profiles[&id].data_key()), "School");
    }

    #[test]
    fn unused_profiles_recover_good_containers_and_count_losses() {
        let mut data = crate::persistence::session::SessionData::fresh(Default::default());
        data.settings.spaces_enabled = true;
        data.extra.insert(
            "unassignedProfiles".into(),
            json!({
                "school": [{"id":"good"}, {"name":"missing id"}, {"id":""}, {"id":"bad\n"}],
                "bad": 42, "../unsafe": []
            }),
        );
        let (state, discarded) = BrowserState::hydrate(data, 1);
        let kept = &state.persisted.unassigned_profiles["school"];
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id.as_str(), "good");
        assert_eq!(discarded, 5);
    }

    #[test]
    fn a_profile_can_have_zero_spaces_before_and_after_use() {
        let (_root, dir, store) = with_spaces();
        act(&store, Action::CreateDataProfile("School".into()));
        let store = restart(&dir, store);
        let state = store.snapshot();
        assert_eq!(state.profile_order.len(), 1);
        let owner = state.persisted.unassigned_profiles.keys().next().unwrap();
        let containers = &state.persisted.unassigned_profiles[owner];
        assert_eq!(local_name(&state, owner), "School");
        let id = create_profile(&store, "Class");
        act(
            &store,
            Action::MoveSpace(id.clone(), Destination::Existing(ProfileId::new(owner))),
        );
        assert_eq!(store.snapshot().profiles[&id].containers, *containers);
        act(&store, Action::DeleteSpace(id));
        let saved = restart(&dir, store).snapshot();
        assert_eq!(saved.persisted.unassigned_profiles[owner], *containers);
        assert!(saved.persisted.data_to_delete.is_empty());
        assert!(saved.persisted.orphaned_profile_data.is_empty());
    }

    #[test]
    fn a_stale_profile_file_cannot_undo_a_saved_move() {
        let (mut state, work, side, home) = three_profiles();
        Arc::make_mut(&mut state.settings).spaces_enabled = true;
        let (_root, dir) = session(&state);
        let store = open(&dir);
        act(
            &store,
            Action::MoveSpace(side.clone(), Destination::Existing(home.clone())),
        );
        assert!(store.flush(WAIT));
        drop(store);
        assert!(!dir.root().join(FILE).exists());
        let old = json!({"version":1,"profiles":{"work":{"parent":work,"spaces":[work,side]}}});
        dir.write_atomic(FILE, old.to_string().as_bytes()).unwrap();
        assert_eq!(
            open(&dir).snapshot().profiles[&side].data_key(),
            home.as_str()
        );
    }

    #[test]
    fn changes_while_spaces_are_off_survive_reactivation_and_restart() {
        for restart_while_off in [false, true] {
            let (state, work, side, home) = three_profiles();
            let (_root, dir) = session(&state);
            let mut store = open(&dir);
            spaces(&store, true);
            spaces(&store, false);
            let original = store.snapshot();
            for profile in [&home, &side] {
                let list = &original.profiles[profile].containers;
                let rename = Action::UpdateContainer {
                    profile: profile.clone(),
                    container: list[0].id.clone(),
                    name: "Private".into(),
                    color: Default::default(),
                    icon: None,
                };
                let remove = Action::DeleteContainer {
                    profile: profile.clone(),
                    container: list[1].id.clone(),
                };
                store.dispatch_batch(vec![rename, remove]).unwrap();
            }
            let create = Action::CreateContainer {
                profile: side.clone(),
                name: "School".into(),
                color: Default::default(),
                icon: None,
            };
            act(&store, create);
            let state = store.snapshot();
            let school = &state.profiles[&side].containers.last().unwrap().id;
            assert!(state.profiles[&work].container(school).is_none());
            let tab = open_tab(&store, &side, Some(school.clone()));
            if restart_while_off {
                store = restart(&dir, store);
            }
            spaces(&store, true);
            for loaded in [store.snapshot(), restart(&dir, store).snapshot()] {
                assert_eq!(loaded.tabs[&tab].container_id.as_ref(), Some(school));
                for id in [&home, &work, &side] {
                    let old = &original.profiles[id].containers;
                    let current = &loaded.profiles[id];
                    assert_eq!(current.container(&old[0].id).unwrap().name, "Private");
                    assert!(current.container(&old[1].id).is_none());
                    let expected = if id == &home { None } else { Some("School") };
                    assert_eq!(current.container(school).map(|c| c.name.as_str()), expected);
                    assert_eq!(
                        current.containers.len(),
                        old.len() - usize::from(id == &home)
                    );
                }
            }
        }
    }

    #[test]
    fn disabling_spaces_before_the_next_save_keeps_the_latest_move() {
        for quit_while_off in [false, true] {
            let (state, _, side, home) = three_profiles();
            let (_root, dir) = session(&state);
            let mut store = open(&dir);
            spaces(&store, true);
            let moved = Action::MoveSpace(side.clone(), Destination::Existing(home.clone()));
            store
                .dispatch_batch(vec![moved, setting("spacesEnabled", false)])
                .unwrap();
            if quit_while_off {
                store = restart(&dir, store);
            }
            spaces(&store, true);
            let saved = restart(&dir, store).snapshot();
            assert_eq!(saved.profiles[&side].data_key(), home.as_str());
        }
    }

    #[test]
    fn sharing_follows_the_data_id() {
        let (state, work, side, home) = three_profiles();
        assert_eq!(sharing_profiles(&state, &work), vec![side.clone()]);
        assert_eq!(shared_with(&state, &side), vec![work.clone(), side.clone()]);
        assert_eq!(shared_with(&state, &home), vec![home.clone()]);
        assert_eq!(data_sharing_profile_ids(&state), vec![work, side]);
    }

    #[test]
    fn top_apps_descriptions_match_the_old_copy() {
        let (state, work, side, _) = three_profiles();
        assert_eq!(
            top_apps_description(&state, &work),
            "Keeps its own Top Apps."
        );
        let store = BrowserStore::in_memory(state, IdGen::with_launch("t"));
        let share = |profile| Action::UpdateProfile {
            profile,
            patch: ProfilePatch::top_apps("profile"),
        };
        act(&store, share(work.clone()));
        let state = store.snapshot();
        assert_eq!(
            top_apps_description(&state, &work),
            "Shares once Side does."
        );
        act(&store, share(side.clone()));
        let state = store.snapshot();
        assert_eq!(
            top_apps_description(&state, &work),
            "Same Top Apps as Side, one live page each."
        );
        assert_eq!(top_app_siblings(&state, &side), vec![work]);
    }
}
