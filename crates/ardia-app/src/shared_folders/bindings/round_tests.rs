use super::*;
use ardia_state::ids::IdGen;

pub(crate) fn mac(launch: &str) -> (Arc<BrowserStore>, ardia_state::WindowId) {
    let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
        launch,
    )));
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(ProfileId::new("default")),
            url: Some("https://home.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    (store, window)
}

pub(crate) fn shared_group(
    store: &BrowserStore,
    window: &ardia_state::WindowId,
    links: &[(&str, &str)],
) -> GroupId {
    let s = store.snapshot();
    let (mut next, group) = with_shared_group(&s, window, "Team Links", store.ids(), 1).unwrap();
    for (title, url) in links {
        let id = ardia_state::TabId::from(store.ids().next("t"));
        let mut tab = ardia_state::tabs::Tab::new(
            id.clone(),
            window.clone(),
            ProfileId::new("default"),
            *url,
            1,
        );
        tab.title = (*title).to_owned();
        tab.pinned_url = Some((*url).to_owned());
        Arc::make_mut(&mut next.tabs).insert(id.clone(), Arc::new(tab));
        let groups = Arc::make_mut(&mut next.groups);
        let g = Arc::make_mut(groups.get_mut(&group).unwrap());
        g.tab_ids.push(id.clone());
        let w = Arc::make_mut(Arc::make_mut(&mut next.windows).get_mut(window).unwrap());
        w.tab_ids.push(id);
    }
    store.replace(next);
    group
}

fn links_in(store: &BrowserStore, group: &GroupId) -> Vec<(String, String)> {
    let s = store.snapshot();
    s.groups[group]
        .tab_ids
        .iter()
        .filter_map(|id| s.tabs.get(id))
        .filter(|t| sf::is_shareable_url(t.pin_home()))
        .map(|t| {
            (
                t.custom_title.clone().unwrap_or_else(|| t.title.clone()),
                t.pin_home().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_share_whose_bind_fails_to_save_reports_not_saved() {
    let data = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let (store, window) = mac("w");
    let group = shared_group(&store, &window, &[]);
    let folders = SharedFolders::new(data.path(), true, store.clone(), Weak::new());
    let made = create(&shared.path().to_string_lossy(), None, "Team Links").unwrap();
    let profile = ProfileId::new("default");
    let key = store.snapshot().groups[&group].pin_key().to_owned();
    std::fs::create_dir_all(data.path().join(DOC).join("in-the-way")).unwrap();
    assert_eq!(
        folders.bind_if_unbound(&profile, &key, &made),
        Binding::NotSaved,
        "Share Folder reported a binding that was never saved"
    );
}

#[test]
fn a_confirmed_profile_move_keeps_the_group_and_only_then_detaches_the_folder() {
    let data = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let (store, window) = mac("m");
    let group = shared_group(
        &store,
        &window,
        &[
            ("Docs", "https://docs.example/"),
            ("News", "https://news.example/"),
        ],
    );
    store
        .dispatch(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap();
    let work = store.snapshot().profile_order.last().cloned().unwrap();
    let folders = SharedFolders::new(data.path(), true, store.clone(), Weak::new());
    let made = create(&shared.path().to_string_lossy(), None, "Team Links").unwrap();
    let profile = ProfileId::new("default");
    let key = store.snapshot().groups[&group].pin_key().to_owned();
    let members = store.snapshot().groups[&group].tab_ids.len();
    folders.bind(&profile, &key, &made.path, Some(made.identity));
    let move_to = |to: ProfileId| Action::MoveGroupToProfile {
        group: group.clone(),
        profile: to,
        background: false,
        place: None,
    };
    assert_eq!(
        removed_group(&move_to(work.clone()), &store.snapshot()),
        Some(group.clone())
    );
    let refused =
        folders.remove_then_detach(&group, || store.dispatch(move_to(ProfileId::new("nobody"))));
    assert_eq!(refused, Removal::Failed);
    assert!(
        folders.bound(&profile, &key).is_some(),
        "a failed move keeps the folder"
    );
    let mut landed = None;
    let moved = folders.remove_then_detach(&group, || {
        let out = store.dispatch(move_to(work.clone()));
        landed = out.as_ref().ok().and_then(|o| o.group.clone());
        out
    });
    assert_eq!(moved, Removal::Detached);
    assert!(folders.bound(&profile, &key).is_none());
    let s = store.snapshot();
    let g = &s.groups[&landed.expect("the moved group")];
    assert!(g.pinned && g.profile_id == work);
    assert_eq!(g.tab_ids.len(), members);
    assert!(g.tab_ids.iter().all(|t| s.tabs[t].profile_id == work));
    assert!(!s.groups.contains_key(&group));
}

#[test]
fn two_macs_share_one_directory() {
    let data_a = tempfile::tempdir().unwrap();
    let data_b = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let (store_a, window_a) = mac("a");
    let (store_b, window_b) = mac("b");
    let group_a = shared_group(
        &store_a,
        &window_a,
        &[
            ("Docs", "https://docs.example/"),
            ("News", "https://news.example/"),
        ],
    );
    let group_b = shared_group(&store_b, &window_b, &[]);
    let a = SharedFolders::new(data_a.path(), true, store_a.clone(), Weak::new());
    let b = SharedFolders::new(data_b.path(), true, store_b.clone(), Weak::new());
    let made = create(&shared.path().to_string_lossy(), None, "Team Links").unwrap();
    let profile = ProfileId::new("default");
    let key_a = store_a.snapshot().groups[&group_a].pin_key().to_owned();
    let key_b = store_b.snapshot().groups[&group_b].pin_key().to_owned();
    a.bind(&profile, &key_a, &made.path, Some(made.identity));
    b.bind(&profile, &key_b, &made.path, Some(made.identity));
    a.round(&profile, &key_a);
    let files: HashSet<String> = std::fs::read_dir(&made.path)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        files.contains("Docs.webloc")
            && files.contains("News.webloc")
            && files.contains(sf::MANIFEST),
        "{files:?}"
    );
    assert_eq!(a.statuses()[0].state, SharedFolderState::Synced);
    b.round(&profile, &key_b);
    assert_eq!(
        links_in(&store_b, &group_b),
        vec![
            ("Docs".to_owned(), "https://docs.example/".to_owned()),
            ("News".to_owned(), "https://news.example/".to_owned())
        ]
    );
    let docs_tab = store_b.snapshot().groups[&group_b]
        .tab_ids
        .iter()
        .find(|id| store_b.snapshot().tabs[*id].pin_home() == "https://docs.example/")
        .cloned()
        .unwrap();
    assert!(store_b.snapshot().tabs[&docs_tab].page.is_asleep());
    b.round(&profile, &key_b);
    assert_eq!(
        links_in(&store_b, &group_b).len(),
        2,
        "a second round changes nothing"
    );
    std::fs::remove_file(Path::new(&made.path).join("News.webloc")).unwrap();
    b.round(&profile, &key_b);
    assert_eq!(
        links_in(&store_b, &group_b),
        vec![("Docs".to_owned(), "https://docs.example/".to_owned())]
    );
    a.round(&profile, &key_a);
    assert_eq!(
        links_in(&store_a, &group_a),
        vec![("Docs".to_owned(), "https://docs.example/".to_owned())]
    );
    let reloaded = load_folders(data_a.path());
    assert_eq!(reloaded.len(), 1);
    b.unbind(&profile, &key_b);
    assert!(b.statuses().is_empty());
}

#[test]
fn dragging_the_last_link_out_keeps_the_shared_folder_empty_and_synced() {
    let data = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let (store, window) = mac("empty-drag");
    let group = shared_group(&store, &window, &[("Docs", "https://docs.example/")]);
    let folders = SharedFolders::new(data.path(), true, store.clone(), Weak::new());
    let made = create(&shared.path().to_string_lossy(), None, "Team Links").unwrap();
    let profile = ProfileId::new("default");
    let key = store.snapshot().groups[&group].pin_key().to_owned();
    folders.bind(&profile, &key, &made.path, Some(made.identity));
    folders.round(&profile, &key);
    assert!(Path::new(&made.path).join("Docs.webloc").exists());
    let link = store.snapshot().groups[&group]
        .tab_ids
        .iter()
        .find(|id| store.snapshot().tabs[*id].pin_home() == "https://docs.example/")
        .cloned()
        .unwrap();
    assert_eq!(store.snapshot().groups[&group].tab_ids, vec![link.clone()]);

    store
        .dispatch(Action::RemoveFromGroups {
            tabs: vec![link.clone()],
        })
        .unwrap();

    let s = store.snapshot();
    assert!(
        s.groups.contains_key(&group),
        "emptied shared folder must stay in the sidebar"
    );
    assert!(s.group_of(link.as_str()).is_none());
    let g = &s.groups[&group];
    assert!(g.pinned && g.parent_id.is_none());
    assert_eq!(g.tab_ids.len(), 1);
    let placeholder = &s.tabs[&g.tab_ids[0]];
    assert_eq!(placeholder.url, sf::EMPTY_FOLDER_URL);
    assert_eq!(placeholder.title, sf::EMPTY_FOLDER_TITLE);
    assert!(placeholder.page.is_asleep());

    folders.round(&profile, &key);
    assert!(
        folders.bound(&profile, &key).is_some(),
        "sync round must keep the emptied shared folder bound"
    );
    assert!(!Path::new(&made.path).join("Docs.webloc").exists());
    assert_eq!(folders.statuses()[0].state, SharedFolderState::Synced);

    store
        .dispatch(Action::DropIntoGroup {
            group: group.clone(),
            tabs: vec![link.clone()],
        })
        .unwrap();
    folders.round(&profile, &key);
    assert!(Path::new(&made.path).join("Docs.webloc").exists());
    assert_eq!(
        links_in(&store, &group),
        vec![("Docs".to_owned(), "https://docs.example/".to_owned())]
    );
    assert_eq!(store.snapshot().groups[&group].tab_ids, vec![link]);
}

#[test]
fn subfolder_move_split_drop_and_delete_keep_shared_folder() {
    let data = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let (store, window) = mac("empty-siblings");
    let home = store.snapshot().windows[&window].tab_ids[0].clone();
    let group = shared_group(&store, &window, &[("Docs", "https://docs.example/")]);
    let folders = SharedFolders::new(data.path(), true, store.clone(), Weak::new());
    let made = create(&shared.path().to_string_lossy(), None, "Team Links").unwrap();
    let profile = ProfileId::new("default");
    let key = store.snapshot().groups[&group].pin_key().to_owned();
    folders.bind(&profile, &key, &made.path, Some(made.identity));
    folders.round(&profile, &key);

    let link = store.snapshot().groups[&group].tab_ids[0].clone();
    let sub = store
        .dispatch(Action::CreateGroup {
            tabs: vec![link],
            name: "Sub".into(),
        })
        .unwrap()
        .group
        .unwrap();
    assert_eq!(
        store.snapshot().groups[&sub].parent_id.as_ref(),
        Some(&group)
    );
    store
        .dispatch(Action::MoveGroup {
            group: sub.clone(),
            before: None,
            pinned: false,
            parent: None,
        })
        .unwrap();
    let s = store.snapshot();
    assert!(
        s.groups.contains_key(&group),
        "moving the only subfolder out must keep the shared folder"
    );
    assert!(!s.groups[&sub].pinned && s.groups[&sub].parent_id.is_none());
    assert_eq!(
        s.tabs[&s.groups[&group].tab_ids[0]].title,
        sf::EMPTY_FOLDER_TITLE
    );
    folders.round(&profile, &key);
    assert!(folders.bound(&profile, &key).is_some());

    store
        .dispatch(Action::MoveGroup {
            group: sub.clone(),
            before: None,
            pinned: true,
            parent: Some(group.clone()),
        })
        .unwrap();
    folders.round(&profile, &key);
    store
        .dispatch(Action::DeleteGroup { group: sub.clone() })
        .unwrap();
    let s = store.snapshot();
    assert!(!s.groups.contains_key(&sub));
    assert!(
        s.groups.contains_key(&group),
        "deleting a subfolder holding all links must keep the shared folder"
    );
    assert_eq!(
        s.tabs[&s.groups[&group].tab_ids[0]].title,
        sf::EMPTY_FOLDER_TITLE
    );
    folders.round(&profile, &key);
    assert!(folders.bound(&profile, &key).is_some());

    let fresh = store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: ardia_state::actions::NewTab {
                url: Some("https://guide.example/".into()),
                background: true,
                ..Default::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    store
        .dispatch(Action::DropIntoGroup {
            group: group.clone(),
            tabs: vec![fresh.clone()],
        })
        .unwrap();
    folders.round(&profile, &key);
    assert_eq!(store.snapshot().groups[&group].tab_ids, vec![fresh.clone()]);

    store
        .dispatch(Action::DropIntoSplit {
            tab: fresh.clone(),
            anchor: home,
            side: ardia_state::splits::SplitSide::Right,
        })
        .unwrap();
    let s = store.snapshot();
    assert!(s.split_of(fresh.as_str()).is_some());
    assert!(
        s.groups.contains_key(&group),
        "splitting the last link out must keep the shared folder"
    );
    assert_eq!(
        s.tabs[&s.groups[&group].tab_ids[0]].title,
        sf::EMPTY_FOLDER_TITLE
    );
    folders.round(&profile, &key);
    assert!(folders.bound(&profile, &key).is_some());

    let plain_tab = store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: ardia_state::actions::NewTab {
                url: Some("https://plain.example/".into()),
                background: true,
                ..Default::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    let plain_group = store
        .dispatch(Action::GroupTabs {
            tabs: vec![plain_tab.clone()],
            name: "Plain".into(),
            pinned: true,
        })
        .unwrap()
        .group
        .unwrap();
    store
        .dispatch(Action::RemoveFromGroups {
            tabs: vec![plain_tab],
        })
        .unwrap();
    assert!(
        !store.snapshot().groups.contains_key(&plain_group),
        "normal non-shared pinned folders still dissolve when emptied"
    );

    let work = store
        .dispatch(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap()
        .profile
        .unwrap();
    store
        .dispatch(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        })
        .unwrap();
    let (next, work_group) =
        with_shared_group(&store.snapshot(), &window, "Work Shared", store.ids(), 2).unwrap();
    store.replace(next);
    let work_key = store.snapshot().groups[&work_group].pin_key().to_owned();
    let work_dir = create(&shared.path().to_string_lossy(), None, "Work Shared").unwrap();
    folders.bind(&work, &work_key, &work_dir.path, Some(work_dir.identity));
    store
        .dispatch(Action::DeleteProfile {
            profile: work.clone(),
        })
        .unwrap();
    assert!(!store.snapshot().profiles.contains_key(&work));
    assert!(!store.snapshot().groups.contains_key(&work_group));
}
