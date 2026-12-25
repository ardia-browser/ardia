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
