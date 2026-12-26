use crate::{BrowserState, ProfileId, profiles::Profile};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Existing(ProfileId),
    New(String),
}

pub fn data_of(state: &BrowserState, id: &ProfileId) -> Option<String> {
    Some(state.profiles.get(id)?.data_key().to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataGroup {
    pub data_id: String,
    pub profile_ids: Vec<ProfileId>,
}

fn ordered(state: &BrowserState) -> impl Iterator<Item = &Arc<Profile>> {
    state
        .profile_order
        .iter()
        .filter_map(|id| state.profiles.get(id))
}

pub fn data_groups(state: &BrowserState) -> Vec<DataGroup> {
    let mut groups = indexmap::IndexMap::new();
    for p in ordered(state) {
        let owner = p.data_key();
        let group = groups.entry(owner).or_insert_with(|| DataGroup {
            data_id: owner.to_owned(),
            profile_ids: Vec::new(),
        });
        group.profile_ids.push(p.id.clone());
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

pub fn can_delete_profile(state: &BrowserState, id: &ProfileId) -> bool {
    let Some(owner) = data_of(state, id) else {
        return false;
    };
    let members = shared_with(state, id);
    members.len() < state.profiles.len()
        && !members
            .iter()
            .any(|member| member.as_str() != owner && owns_shared_data(state, member))
}

pub fn can_delete_space(state: &BrowserState, id: &ProfileId) -> bool {
    !owns_shared_data(state, id) && !sharing_profiles(state, id).is_empty()
}

pub fn local_name(state: &BrowserState, owner: &str) -> String {
    state
        .settings
        .local_profile_names
        .get(owner)
        .cloned()
        .unwrap_or_else(|| {
            let owners: indexmap::IndexSet<_> =
                state.profiles.values().map(|p| p.data_key()).collect();
            format!(
                "Unnamed Profile {}",
                owners.get_index_of(owner).unwrap_or(0) + 1
            )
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
    ordered(state)
        .filter(|p| p.data_key() == profile.data_key())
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
    use crate::persistence::{DataDir, Limits, profile_config::FILE, session::SESSION};
    use crate::{Action, BrowserStore, IdGen, settings::SettingsPatch};
    use serde_json::{Value, json};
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

    fn read(dir: &DataDir, file: &str) -> Value {
        dir.read_json(file, Limits::DOCUMENT).unwrap().unwrap()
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
        assert!(!can_delete_space(&state, &work));
        assert!(can_delete_space(&state, &side));
        assert!(!can_delete_space(&state, &home));
        let settings = Arc::make_mut(&mut state.settings);
        settings
            .local_profile_names
            .insert("work".into(), "Personal".into());
        assert_eq!(
            local_name(&state, &data_of(&state, &side).unwrap()),
            "Personal"
        );
        assert_eq!(local_name(&state, home.as_str()), "Unnamed Profile 2");
        assert_eq!(state.profiles[&work].name, "Work");
    }

    #[test]
    fn moving_the_parent_preserves_its_folder_and_recovers_its_name() {
        let (mut initial, owner, side, home) = three_profiles();
        let settings = Arc::make_mut(&mut initial.settings);
        settings.spaces_enabled = true;
        settings
            .local_profile_names
            .insert(owner.to_string(), "Personal".into());
        let (_root, dir) = session(&initial);
        let store = open(&dir);
        let to_home = |id| Action::MoveSpace(id, Destination::Existing(home.clone()));
        act(&store, to_home(owner.clone()));
        let state = store.snapshot();
        assert_eq!(state.profiles.len(), 3);
        assert!(!can_delete_profile(&state, &home));
        let delete = Action::DeleteProfile {
            profile: owner.clone(),
        };
        assert!(store.dispatch(delete).is_err());
        assert_eq!(state.engine_profile(&side), owner.as_str());
        assert!(store.flush(WAIT));
        drop(store);
        let saved = &read(&dir, FILE)["profiles"];
        assert_eq!(saved[owner.as_str()]["parent"], side.as_str());
        assert_eq!(saved[home.as_str()]["parent"], home.as_str());

        let settings = Arc::make_mut(&mut initial.settings);
        settings.spaces_enabled = false;
        settings
            .local_profile_names
            .insert(owner.to_string(), "Stale".into());
        dir.write_atomic(SESSION, initial.session_json().as_bytes())
            .unwrap();
        let store = open(&dir);
        assert_eq!(store.snapshot().profiles[&owner].data_id, None);
        spaces(&store, true);
        let state = store.snapshot();
        assert_eq!(state.profiles[&owner].data_key(), home.as_str());
        assert_eq!(local_name(&state, owner.as_str()), "Personal");
        act(&store, to_home(side));
        let after = restart(&dir, store).snapshot();
        assert_eq!(after.profiles.len(), 4);
        assert!(representative(&after, owner.as_str()).is_some());
    }

    fn check_recovery(doc: &[u8], newer: bool) {
        for at_launch in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let dir = DataDir::new(root.path());
            let mut store = open(&dir);
            spaces(&store, true);
            dir.write_atomic(FILE, doc).unwrap();
            if at_launch {
                let tab = open_tab(&store, &ProfileId::default_profile(), None);
                store = restart(&dir, store);
                assert!(store.snapshot().tabs.contains_key(&tab));
                assert!(store.flush(WAIT));
                assert_eq!(dir.list("profiles-unreadable-").len(), usize::from(!newer));
            }
            let id = create_profile(&store, "Study");
            let tab = open_tab(&store, &id, None);
            let saved = restart(&dir, store).snapshot();
            assert_eq!(saved.profiles[&id].name, "Study");
            assert_eq!(saved.tabs[&tab].profile_id, id);
            let backups = dir.list("profiles-unreadable-");
            let kept = if newer {
                assert!(backups.is_empty());
                FILE
            } else {
                assert_eq!(
                    read(&dir, FILE)["profiles"][id.as_str()]["parent"],
                    id.as_str()
                );
                assert_eq!(backups.len(), 1);
                &backups[0]
            };
            assert_eq!(dir.read(kept, 4096).unwrap().unwrap(), doc);
        }
    }

    #[test]
    fn damaged_profiles_are_kept_aside_and_new_profiles_survive_restart() {
        for bad in [
            "{",
            "",
            "{}",
            r#"{"version":1,"profiles":[]}"#,
            r#"{"version":1,"profiles":{"a":{"parent":"b","spaces":["a"]}}}"#,
            r#"{"version":1,"profiles":{"a":{"parent":"a","spaces":["a","a"]}}}"#,
            r#"{"version":1,"profiles":{"a":{"parent":"a","spaces":["a"]},"b":{"parent":"a","spaces":["a"]}}}"#,
        ] {
            check_recovery(bad.as_bytes(), false);
        }
        check_recovery(&[0xff], false);
    }

    #[test]
    fn newer_profiles_stay_untouched_while_the_session_saves() {
        for doc in [r#"{"version":2}"#, r#"{"version":2.0}"#] {
            check_recovery(doc.as_bytes(), true);
        }
    }

    #[test]
    fn an_unwritable_profiles_file_does_not_block_session_saves() {
        let root = tempfile::tempdir().unwrap();
        let dir = DataDir::new(root.path());
        let store = open(&dir);
        spaces(&store, true);
        std::fs::rename(root.path().join(FILE), root.path().join("old")).unwrap();
        std::fs::create_dir(root.path().join(FILE)).unwrap();
        for name in ["Study", "Work"] {
            let id = create_profile(&store, name);
            assert!(!store.flush(WAIT));
            assert_eq!(read(&dir, SESSION)["profiles"][id.as_str()]["name"], name);
        }
        std::fs::remove_dir(root.path().join(FILE)).unwrap();
        assert!(store.flush(WAIT));
        assert_eq!(read(&dir, FILE)["profiles"].as_object().unwrap().len(), 3);
    }

    #[test]
    fn containers_created_while_spaces_are_off_keep_their_tabs() {
        for restart_while_off in [false, true] {
            let (state, work, side, _) = three_profiles();
            let (_root, dir) = session(&state);
            let mut store = open(&dir);
            spaces(&store, true);
            spaces(&store, false);
            let create = Action::CreateContainer {
                profile: side.clone(),
                name: "School".into(),
                color: Default::default(),
                icon: None,
            };
            act(&store, create);
            let state = store.snapshot();
            let id = &state.profiles[&side].containers.last().unwrap().id;
            assert!(state.profiles[&work].container(id).is_none());
            let tab = open_tab(&store, &side, Some(id.clone()));
            if restart_while_off {
                store = restart(&dir, store);
            }
            spaces(&store, true);
            let before = store.snapshot();
            let after = restart(&dir, store).snapshot();
            for loaded in [before, after] {
                assert_eq!(loaded.tabs[&tab].container_id.as_ref(), Some(id));
                for member in [&work, &side] {
                    let saved = loaded.profiles[member].container(id).unwrap();
                    assert_eq!(saved.name, "School");
                }
            }
        }
    }

    #[test]
    fn turning_spaces_back_on_keeps_container_edits_and_deletions() {
        let (state, work, side, home) = three_profiles();
        let (_root, dir) = session(&state);
        let store = open(&dir);
        spaces(&store, true);
        spaces(&store, false);
        let original = store.snapshot();
        for id in [&home, &side] {
            let list = &original.profiles[id].containers;
            let rename = Action::UpdateContainer {
                profile: id.clone(),
                container: list[0].id.clone(),
                name: "Private".into(),
                color: Default::default(),
                icon: None,
            };
            let remove = Action::DeleteContainer {
                profile: id.clone(),
                container: list[1].id.clone(),
            };
            store.dispatch_batch(vec![rename, remove]).unwrap();
        }
        spaces(&store, true);
        let after = restart(&dir, store).snapshot();
        for id in [home, work, side] {
            let old = &original.profiles[&id].containers;
            let current = &after.profiles[&id];
            assert_eq!(current.container(&old[0].id).unwrap().name, "Private");
            assert!(current.container(&old[1].id).is_none());
            assert_eq!(current.containers.len(), old.len() - 1);
        }
    }

    #[test]
    fn an_enabled_legacy_session_seeds_profiles_without_an_edit() {
        let (mut state, _, _, _) = three_profiles();
        Arc::make_mut(&mut state.settings).spaces_enabled = true;
        let (_root, dir) = session(&state);
        assert!(open(&dir).flush(WAIT));
        assert!(dir.exists(FILE));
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
    fn spaces_seed_the_profile_file_and_leave_it_alone_while_disabled() {
        let (state, work, side, home) = three_profiles();
        let (_root, dir) = session(&state);
        let store = open(&dir);
        let file = dir.root().join(FILE);
        assert!(!file.exists());
        spaces(&store, true);
        let original = std::fs::read(&file).unwrap();
        assert_eq!(
            read(&dir, FILE)["profiles"][work.as_str()]["spaces"],
            json!(["work", "side"])
        );
        spaces(&store, false);
        act(
            &store,
            setting("localProfileNames", json!({"work":"Stale"})),
        );
        assert!(store.flush(WAIT));
        assert_eq!(std::fs::read(&file).unwrap(), original);
        spaces(&store, true);
        assert!(store.snapshot().settings.local_profile_names.is_empty());
        let target = Destination::Existing(home.clone());
        act(&store, Action::MoveSpace(side.clone(), target));
        assert!(store.flush(WAIT));
        let group = &read(&dir, FILE)["profiles"][home.as_str()];
        assert!(group["spaces"].as_array().unwrap().contains(&json!(side)));
        assert_eq!(
            read(&dir, SESSION)["profiles"][side.as_str()]["dataId"],
            home.as_str()
        );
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
