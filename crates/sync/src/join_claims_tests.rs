use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Value, json};
use state::actions::{Action, NewTab};
use state::model::TabPin;
use state::sync_engine::scope::{ExtractContext, ScopeState};
use state::{BrowserState, ProfileId};

use super::tests::{Mac, mac, open_win, pstr, tmp};

const TILES: [&str; 2] = ["https://mail.example/", "https://chat.example/channels/@me"];
const GROUP: &str = "Work";
const MEMBER: &str = "https://docs.example/";

fn profile() -> ProfileId {
    ProfileId::new("default")
}

fn set_up(m: &Mac, tiles: &[&str], group: bool) {
    let shown = m
        .store
        .snapshot()
        .main_window_for(Some(&profile()))
        .cloned();
    let win = shown.unwrap_or_else(|| open_win(&m.store, &profile(), None));
    let open = |url: &str| {
        let tab = NewTab {
            url: Some(url.into()),
            ..NewTab::default()
        };
        let act = Action::NewTab {
            window: win.clone(),
            tab,
        };
        m.store.dispatch(act).unwrap().tab.unwrap()
    };
    for url in tiles {
        let tab = open(url);
        let pin = Some(TabPin::TILE);
        m.store.dispatch(Action::SetPin { tab, pin }).unwrap();
    }
    if group {
        let tabs = vec![open(MEMBER)];
        let name = GROUP.to_owned();
        let act = Action::GroupTabs {
            tabs,
            name,
            pinned: true,
        };
        m.store.dispatch(act).unwrap();
    }
}

#[derive(Debug, PartialEq)]
struct Area {
    pins: BTreeMap<String, BTreeSet<String>>,
    groups: BTreeMap<String, BTreeSet<String>>,
}

fn area(s: &BrowserState) -> Area {
    let mine = |p: &ProfileId| *p == profile();
    let pinned_groups = || {
        s.groups
            .values()
            .filter(|g| g.pinned && mine(&g.profile_id))
    };
    let members: BTreeSet<&str> = pinned_groups()
        .flat_map(|g| g.tab_ids.iter().map(|t| t.as_str()))
        .collect();
    let mut pins: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for t in s.tabs.values().filter(|t| mine(&t.profile_id)) {
        if t.pin.is_some() || members.contains(t.id.as_str()) {
            let keys = pins.entry(t.pin_home().to_owned()).or_default();
            keys.insert(t.pin_key().to_owned());
        }
    }
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for g in pinned_groups() {
        let keys = groups.entry(g.name.clone()).or_default();
        keys.insert(g.pin_key().to_owned());
    }
    Area { pins, groups }
}

fn join(a_tiles: &[&str], a_group: bool, b_tiles: &[&str], b_group: bool, a_first: bool) {
    let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
    set_up(&a, a_tiles, a_group);
    set_up(&b, b_tiles, b_group);
    let path = pstr(folder.path());
    a.engine.turn_on(&path).unwrap();
    a.cycles(2);
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    for i in 0..10 {
        let (first, second) = if a_first == (i % 2 == 0) {
            (&a, &b)
        } else {
            (&b, &a)
        };
        first.cycles(1);
        second.cycles(1);
    }
    let case = format!("A {a_tiles:?} group {a_group}, B {b_tiles:?} group {b_group}");
    let (on_a, on_b) = (area(&a.store.snapshot()), area(&b.store.snapshot()));
    assert_eq!(on_a, on_b, "{case}: the two computers disagree");
    let expected: BTreeSet<&str> = a_tiles.iter().chain(b_tiles).copied().collect();
    for url in &expected {
        let keys = on_a.pins.get(*url).map_or(0, BTreeSet::len);
        assert_eq!(keys, 1, "{case}: {url} is pinned {keys} times: {on_a:?}");
    }
    let grouped = usize::from(a_group || b_group);
    let groups = on_a.groups.get(GROUP).map_or(0, BTreeSet::len);
    assert_eq!(groups, grouped, "{case}: {GROUP} is there {groups} times");
    let members = on_a.pins.get(MEMBER).map_or(0, BTreeSet::len);
    assert_eq!(members, grouped, "{case}: its tab is there {members} times");
    assert_eq!(
        on_a.pins.len(),
        expected.len() + grouped,
        "{case}: {on_a:?}"
    );
}

#[test]
fn two_computers_with_the_same_pins_and_group_end_with_one_of_each() {
    join(&TILES, true, &TILES, true, false);
}

#[test]
fn every_overlap_of_pins_and_groups_joins_without_duplicates_or_losses() {
    let subsets: [&[&str]; 4] = [&[], &TILES[..1], &TILES[1..], &TILES];
    for a_tiles in subsets {
        for b_tiles in subsets {
            for (a_group, b_group) in [(false, false), (true, false), (false, true), (true, true)] {
                for a_first in [false, true] {
                    join(a_tiles, a_group, b_tiles, b_group, a_first);
                }
            }
        }
    }
}

fn open_tabs(s: &BrowserState) -> BTreeMap<String, usize> {
    let mut urls: BTreeMap<String, usize> = BTreeMap::new();
    for t in s.tabs.values() {
        if t.profile_id == profile() && t.pin.is_none() && t.url.starts_with("https://open.") {
            *urls.entry(t.url.clone()).or_default() += 1;
        }
    }
    urls
}

#[test]
fn a_computer_joining_one_that_syncs_open_tabs_keeps_one_of_each_tab_both_had() {
    use state::actions::ProfilePatch;
    let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
    let shared = ["https://open.example/a", "https://open.example/b"];
    for m in [&a, &b] {
        let win = open_win(&m.store, &profile(), Some(shared[0]));
        let tab = NewTab {
            url: Some(shared[1].into()),
            ..NewTab::default()
        };
        m.store
            .dispatch(Action::NewTab { window: win, tab })
            .unwrap();
    }
    let path = pstr(folder.path());
    a.engine.turn_on(&path).unwrap();
    a.cycles(1);
    let patch = ProfilePatch {
        sync_tabs: Some(true),
        ..ProfilePatch::default()
    };
    let act = Action::UpdateProfile {
        profile: profile(),
        patch,
    };
    a.store.dispatch(act).unwrap();
    assert!(a.engine.set_open_tabs_synced(&profile(), true));
    a.cycles(2);
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    for _ in 0..10 {
        b.cycles(1);
        a.cycles(1);
    }
    let synced = b.store.snapshot().profiles[&profile()].sync_tabs;
    assert!(synced, "the joining computer took the open tabs switch");
    let expected: BTreeMap<String, usize> = shared.iter().map(|u| ((*u).to_owned(), 1)).collect();
    assert_eq!(open_tabs(&b.store.snapshot()), expected);
    assert_eq!(open_tabs(&a.store.snapshot()), expected);
}

#[test]
fn every_profile_adapter_keyed_by_this_computers_ids_waits_until_the_scope_joins() {
    use super::adapters::pinned::open_tabs::OPEN_TABS;
    use super::adapters::pinned::{
        GROUP_LOOK, PIN_HOME, PIN_LETTERS, PIN_ORDER, PIN_ROW, TILE_FOLDER,
    };
    use super::adapters::{self, BOOKMARK, DEVICE_TABS, HISTORY, SEND, extensions::EXTENSION};
    use state::actions::ProfilePatch;
    let local_ids = [
        "pin",
        TILE_FOLDER,
        PIN_ROW,
        PIN_ORDER,
        GROUP_LOOK,
        PIN_HOME,
        PIN_LETTERS,
        OPEN_TABS,
    ];
    let shared_ids = [
        BOOKMARK,
        HISTORY,
        sync_protocol::logins::PASSWORD_PREFIX,
        EXTENSION,
        DEVICE_TABS,
        SEND,
    ];
    let (folder, a) = (tmp(), mac("pc-a"));
    a.engine.turn_on(&pstr(folder.path())).unwrap();
    a.cycles(1);
    let patch = ProfilePatch {
        sync_tabs: Some(true),
        ..ProfilePatch::default()
    };
    let act = Action::UpdateProfile {
        profile: profile(),
        patch,
    };
    a.store.dispatch(act).unwrap();
    assert!(a.engine.set_open_tabs_synced(&profile(), true));
    let inner = a.engine.inner.lock();
    let device = inner.doc.lock().device_id.clone().unwrap();
    let cx = a.engine.context(&inner, &device, None);
    let mut list = adapters::profile_adapters(&cx, &profile(), false, true);
    let joining = ScopeState {
        await_remote: Some(true),
        ..ScopeState::default()
    };
    let joined = ScopeState {
        joined: true,
        ..ScopeState::default()
    };
    let now = state::store::now_ms();
    let mut seen = BTreeSet::new();
    for adapter in &mut list {
        let prefix = adapter.prefix().to_owned();
        seen.insert(prefix.clone());
        if local_ids.contains(&prefix.as_str()) {
            assert!(
                adapter
                    .extract(&ExtractContext::new(&joining, now))
                    .is_none(),
                "{prefix} records are keyed by this computer's tab and group ids, so it must \
                 publish nothing while the scope joins another computer and claim matching remote \
                 records instead of publishing duplicates"
            );
        } else {
            assert!(
                shared_ids.contains(&prefix.as_str()),
                "{prefix} is a new profile adapter: list it with the adapters keyed by ids every \
                 computer shares, or with the ones keyed by this computer's ids (which must wait \
                 until the scope joins)"
            );
        }
        if prefix == "pin" {
            let after = adapter.extract(&ExtractContext::new(&joined, now));
            assert!(after.is_some(), "a joined scope publishes its pins");
        }
    }
    assert!(local_ids.iter().all(|p| seen.contains(*p)), "{seen:?}");
}

fn window_of(m: &Mac) -> state::WindowId {
    let shown = m
        .store
        .snapshot()
        .main_window_for(Some(&profile()))
        .cloned();
    shown.unwrap_or_else(|| open_win(&m.store, &profile(), None))
}

fn open_in(m: &Mac, url: &str) -> state::TabId {
    let tab = NewTab {
        url: Some(url.into()),
        ..NewTab::default()
    };
    let act = Action::NewTab {
        window: window_of(m),
        tab,
    };
    m.store.dispatch(act).unwrap().tab.unwrap()
}

fn pin_as(m: &Mac, url: &str, pin: TabPin) -> state::TabId {
    let tab = open_in(m, url);
    let act = Action::SetPin {
        tab: tab.clone(),
        pin: Some(pin),
    };
    m.store.dispatch(act).unwrap();
    tab
}

fn pinned_group(m: &Mac, name: &str, urls: &[&str]) {
    let tabs = urls.iter().map(|u| open_in(m, u)).collect();
    let act = Action::GroupTabs {
        tabs,
        name: name.to_owned(),
        pinned: true,
    };
    m.store.dispatch(act).unwrap();
}

fn joined(set_a: impl Fn(&Mac), set_b: impl Fn(&Mac)) -> (Mac, Mac, tempfile::TempDir) {
    let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
    set_a(&a);
    set_b(&b);
    let path = pstr(folder.path());
    a.engine.turn_on(&path).unwrap();
    a.cycles(2);
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    for _ in 0..10 {
        b.cycles(1);
        a.cycles(1);
    }
    (a, b, folder)
}

fn homes(m: &Mac) -> BTreeMap<String, usize> {
    area(&m.store.snapshot())
        .pins
        .into_iter()
        .map(|(home, keys)| (home, keys.len()))
        .collect()
}

#[test]
fn a_pin_away_from_home_is_matched_by_its_home_not_the_page_it_shows() {
    let (home, page) = ("https://home.example/", "https://page.example/");
    let (a, b, _folder) = joined(
        |a| {
            pin_as(a, page, TabPin::TILE);
        },
        |b| {
            let tab = pin_as(b, home, TabPin::TILE);
            let update = state::actions::PageUpdate {
                url: Some(page.into()),
                ..Default::default()
            };
            b.store
                .dispatch(Action::UpdatePage { tab, update })
                .unwrap();
        },
    );
    let expected = BTreeMap::from([(home.to_owned(), 1), (page.to_owned(), 1)]);
    assert_eq!(homes(&b), expected, "the joining computer kept both pins");
    assert_eq!(homes(&a), expected, "the other computer got the second pin");
}

fn prepare_folder_pin(m: &Mac, nested: bool, saved: &str, page: &str) {
    pinned_group(m, GROUP, &[MEMBER]);
    let tab = m.store.snapshot().groups[&group_named(m, GROUP)].tab_ids[0].clone();
    if nested {
        pinned_group(m, "Outer", &[TILES[0]]);
        nest_under(m, GROUP, "Outer");
    }
    m.store
        .dispatch(Action::SetPinnedUrl {
            tab: tab.clone(),
            url: Some(saved.into()),
        })
        .unwrap();
    let update = state::actions::PageUpdate {
        url: Some(page.into()),
        ..Default::default()
    };
    m.store
        .dispatch(Action::UpdatePage {
            tab: tab.clone(),
            update,
        })
        .unwrap();
    let s = m.store.snapshot();
    assert_eq!(s.tabs[&tab].pin_home(), saved);
    assert_eq!(s.tabs[&tab].url, page);
}

#[test]
fn folder_pins_join_by_saved_address_across_every_pair_of_open_pages() {
    let changed = "https://changed.example/";
    for nested in [false, true] {
        for home in [changed, MEMBER] {
            for page_a in [MEMBER, changed] {
                for page_b in [MEMBER, changed] {
                    let (a, b, _folder) = joined(
                        |a| prepare_folder_pin(a, nested, MEMBER, page_a),
                        |b| prepare_folder_pin(b, nested, home, page_b),
                    );
                    let expected = BTreeMap::from([(MEMBER, 1), (home, 1)]);
                    for m in [&b, &a] {
                        let s = m.store.snapshot();
                        let mut actual: BTreeMap<&str, usize> = BTreeMap::new();
                        for id in &s.groups[&group_named(m, GROUP)].tab_ids {
                            *actual.entry(s.tabs[id].pin_home()).or_default() += 1;
                        }
                        assert_eq!(
                            actual, expected,
                            "{}: nested {nested}, home {home}, pages {page_a} and {page_b}",
                            m.name
                        );
                    }
                }
            }
        }
    }
}

fn claimed(s: &BrowserState, remotes: &[(&str, &str, Option<Value>)]) -> BrowserState {
    use super::adapters::pinned::{PIN_GROUP, PIN_HOME, PIN_TAB, claims};
    use state::sync_engine::scope::{ApplyRecords, SyncRecord};

    let mut scope = ScopeState {
        await_remote: Some(true),
        ..ScopeState::default()
    };
    let mut add = |key: String, v| {
        let record = SyncRecord {
            h: "0000000000002-0000-other".into(),
            v,
            o: ("other".into(), 2),
        };
        scope.put_record(&key, record);
    };
    add(format!("{PIN_GROUP}folder"), json!({"n": GROUP}));
    for (key, page, saved) in remotes {
        add(format!("{PIN_TAB}{key}"), json!({"g": "folder", "u": page}));
        if let Some(saved) = saved {
            add(format!("{PIN_HOME}{key}"), saved.clone());
        }
    }
    let records = ApplyRecords::new(&scope, 2, 0, false, &|| false);
    let visible = scope.visible("pin");
    let mut s = s.clone();
    claims::claim_unsynced(&mut s, &profile(), &visible, &records);
    s
}

#[test]
fn a_folder_pin_falls_back_to_the_page_only_without_a_usable_synced_address() {
    let m = mac("pc-joining");
    prepare_folder_pin(&m, false, MEMBER, TILES[0]);
    let s = m.store.snapshot();
    let tab = s.groups[&group_named(&m, GROUP)].tab_ids[0].clone();
    for (saved, matches) in [
        (None, true),
        (Some(json!(null)), true),
        (Some(json!("about:blank")), true),
        (Some(json!("file:///tmp/old")), true),
        (Some(json!(MEMBER)), true),
        (Some(json!(TILES[0])), false),
    ] {
        let after = claimed(&s, &[("remote", TILES[0], saved)]);
        assert_eq!(after.tabs[&tab].pin_key() == "remote", matches);
    }
}

#[test]
fn a_saved_address_and_a_page_both_claim_a_folder_pin_whenever_they_can() {
    let m = mac("pc-joining");
    pinned_group(&m, GROUP, &[MEMBER, TILES[0]]);
    let start = m.store.snapshot();
    let ids = start.groups[&group_named(&m, GROUP)].tab_ids.clone();
    let urls = [MEMBER, TILES[0]];
    let pick = |bits: usize, at: usize| urls[(bits >> at) & 1];
    for local in 0..16 {
        let mut s = (*start).clone();
        for (n, id) in ids.iter().enumerate() {
            let tabs = Arc::make_mut(&mut s.tabs);
            let tab = Arc::make_mut(tabs.get_mut(id).unwrap());
            tab.pinned_url = Some(pick(local, n * 2).into());
            tab.url = pick(local, n * 2 + 1).into();
        }
        for remote in 0..36 {
            let of = |key, n: usize| {
                let saved = [None, Some(urls[0]), Some(urls[1])][n / 2];
                (key, urls[n % 2], saved)
            };
            let remotes = [of("first", remote % 6), of("second", remote / 6)];
            let sent = remotes.map(|(key, page, saved)| (key, page, saved.map(|u| json!(u))));
            let after = claimed(&s, &sent);
            let same = |l: usize, (_, page, saved): (&str, &str, Option<&str>)| {
                let tab = &s.tabs[&ids[l]];
                match saved {
                    Some(saved) => tab.pin_home() == saved,
                    None => tab.pin_home() == page || tab.url == page,
                }
            };
            let mut order = remotes;
            order.sort_by_key(|r| r.2.is_none());
            let [x, y] = order;
            let fits = |r| same(0, r) || same(1, r);
            let both = (same(0, x) && same(1, y)) || (same(1, x) && same(0, y));
            let claimant = |key| ids.iter().position(|id| after.tabs[id].pin_key() == key);
            let found = order.map(|r| claimant(r.0));
            let claims = found.map(|l| l.is_some());
            let case = format!("local {local}, remotes {order:?}");
            let expected = [fits(x), both || (!fits(x) && fits(y))];
            assert_eq!(claims, expected, "{case}");
            for (l, r) in found.into_iter().zip(order) {
                assert!(l.is_none_or(|l| same(l, r)), "{case}");
            }
        }
    }
}

#[test]
fn pairing_keeps_every_earlier_match_and_adds_each_later_one_that_fits() {
    fn fit(remotes: &[usize], free: u32, same: &dyn Fn(&usize, &usize) -> bool) -> bool {
        let Some((r, rest)) = remotes.split_first() else {
            return true;
        };
        (0..3).any(|l| free >> l & 1 == 1 && same(&l, r) && fit(rest, free & !(1 << l), same))
    }

    for links in 0u32..1 << 12 {
        let same = |l: &usize, r: &usize| links >> (l * 4 + r) & 1 == 1;
        let pairs = super::adapters::pinned::claims::pair_most(&[0, 1, 2], &[0, 1, 2, 3], same);
        let mut expected = Vec::new();
        for r in 0..4 {
            expected.push(r);
            if !fit(&expected, 0b111, &same) {
                expected.pop();
            }
        }
        let locals: BTreeSet<usize> = pairs.iter().map(|pair| pair.0).collect();
        let mut remotes: Vec<usize> = pairs.iter().map(|pair| pair.1).collect();
        remotes.sort();
        assert_eq!(remotes, expected, "links {links:012b}");
        assert_eq!(locals.len(), pairs.len(), "links {links:012b}");
        assert!(pairs.iter().all(|(l, r)| same(l, r)), "links {links:012b}");
    }
}

#[test]
fn a_claimed_pinned_group_keeps_the_members_only_the_joining_computer_had() {
    let (shared, only_a, only_b) = (
        "https://shared.example/",
        "https://only-a.example/",
        "https://only-b.example/",
    );
    let (a, b, _folder) = joined(
        |a| pinned_group(a, GROUP, &[shared, only_a]),
        |b| pinned_group(b, GROUP, &[shared, only_b]),
    );
    let expected = BTreeMap::from([
        (only_a.to_owned(), 1),
        (only_b.to_owned(), 1),
        (shared.to_owned(), 1),
    ]);
    for m in [&a, &b] {
        let here = area(&m.store.snapshot());
        assert_eq!(homes(m), expected, "{}: {here:?}", m.name);
        assert_eq!(here.groups[GROUP].len(), 1, "{}: {here:?}", m.name);
    }
}

#[test]
fn a_claimed_pin_takes_the_row_the_other_computer_put_it_in() {
    let url = "https://row.example/";
    let (a, b, _folder) = joined(
        |a| {
            pin_as(a, url, TabPin::Row);
        },
        |b| {
            pin_as(b, url, TabPin::TILE);
        },
    );
    for m in [&a, &b] {
        let s = m.store.snapshot();
        let pins: Vec<_> = s
            .tabs
            .values()
            .filter(|t| t.url == url && t.pin.is_some())
            .map(|t| t.pin.clone())
            .collect();
        assert_eq!(pins, [Some(TabPin::Row)], "{}", m.name);
    }
}

#[test]
fn pins_on_two_routes_of_one_hash_routed_app_stay_two_pins() {
    let (inbox, settings) = (
        "https://app.example/#/inbox",
        "https://app.example/#/settings",
    );
    let (a, b, _folder) = joined(
        |a| {
            pin_as(a, inbox, TabPin::TILE);
        },
        |b| {
            pin_as(b, settings, TabPin::TILE);
        },
    );
    let expected = BTreeMap::from([(inbox.to_owned(), 1), (settings.to_owned(), 1)]);
    assert_eq!(homes(&b), expected, "the joining computer kept its route");
    assert_eq!(
        homes(&a),
        expected,
        "the other computer got the second route"
    );
}

fn group_named(m: &Mac, name: &str) -> state::GroupId {
    let s = m.store.snapshot();
    let group = s.groups.values().find(|g| g.name == name && g.pinned);
    group.expect("the pinned group").id.clone()
}

#[test]
fn a_claimed_pinned_group_keeps_the_nested_group_only_the_joining_computer_had() {
    let (shared, nested) = ("https://shared.example/", "https://project.example/");
    let (a, b, _folder) = joined(
        |a| pinned_group(a, GROUP, &[shared]),
        |b| {
            pinned_group(b, GROUP, &[shared]);
            pinned_group(b, "Projects", &[nested]);
            let act = Action::MoveGroup {
                group: group_named(b, "Projects"),
                before: None,
                pinned: true,
                parent: Some(group_named(b, GROUP)),
            };
            b.store.dispatch(act).unwrap();
            let s = b.store.snapshot();
            let projects = &s.groups[&group_named(b, "Projects")];
            let set_up = (projects.parent_id.clone(), projects.pinned);
            assert_eq!(
                set_up,
                (Some(group_named(b, GROUP)), true),
                "{:?}",
                area(&s)
            );
        },
    );
    for m in [&b, &a] {
        let s = m.store.snapshot();
        let here = area(&s);
        assert_eq!(here.groups[GROUP].len(), 1, "{}: {here:?}", m.name);
        let nested_groups = here.groups.get("Projects").map_or(0, BTreeSet::len);
        assert_eq!(nested_groups, 1, "{}: {here:?}", m.name);
        let projects = group_named(m, "Projects");
        let parent = s.groups[&projects].parent_id.clone();
        assert_eq!(parent, Some(group_named(m, GROUP)), "{}", m.name);
        let inside: Vec<&str> = s.groups[&projects]
            .tab_ids
            .iter()
            .map(|id| s.tabs[id].url.as_str())
            .collect();
        assert_eq!(inside, [nested], "{}: {here:?}", m.name);
    }
}

#[test]
fn a_nested_group_never_takes_the_place_of_a_top_level_group_with_its_name() {
    let (work, project) = ("https://work.example/", "https://project.example/");
    let (a, b, _folder) = joined(
        |a| pinned_group(a, "Projects", &[project]),
        |b| {
            pinned_group(b, GROUP, &[work]);
            pinned_group(b, "Projects", &[project]);
            let act = Action::MoveGroup {
                group: group_named(b, "Projects"),
                before: None,
                pinned: true,
                parent: Some(group_named(b, GROUP)),
            };
            b.store.dispatch(act).unwrap();
        },
    );
    for m in [&b, &a] {
        let s = m.store.snapshot();
        let here = area(&s);
        let groups = |name: &str| here.groups.get(name).map_or(0, BTreeSet::len);
        assert_eq!(groups(GROUP), 1, "{}: {here:?}", m.name);
        assert_eq!(groups("Projects"), 2, "{}: {here:?}", m.name);
        let work_id = group_named(m, GROUP);
        let parents: BTreeSet<Option<state::GroupId>> = s
            .groups
            .values()
            .filter(|g| g.name == "Projects" && g.pinned)
            .map(|g| g.parent_id.clone())
            .collect();
        assert_eq!(parents, BTreeSet::from([None, Some(work_id)]), "{}", m.name);
    }
}

fn nest_under(m: &Mac, child: &str, parent: &str) {
    let act = Action::MoveGroup {
        group: group_named(m, child),
        before: None,
        pinned: true,
        parent: Some(group_named(m, parent)),
    };
    m.store.dispatch(act).unwrap();
}

#[test]
fn a_claimed_nested_group_keeps_the_tabs_and_groups_only_the_joining_computer_had_inside_it() {
    let (work, project, extra, deep) = (
        "https://work.example/",
        "https://project.example/",
        "https://extra.example/",
        "https://deep.example/",
    );
    let (a, b, _folder) = joined(
        |a| {
            pinned_group(a, GROUP, &[work]);
            pinned_group(a, "Projects", &[project]);
            nest_under(a, "Projects", GROUP);
        },
        |b| {
            pinned_group(b, GROUP, &[work]);
            pinned_group(b, "Projects", &[project, extra]);
            nest_under(b, "Projects", GROUP);
            pinned_group(b, "Drafts", &[deep]);
            nest_under(b, "Drafts", "Projects");
        },
    );
    for m in [&b, &a] {
        let s = m.store.snapshot();
        let here = area(&s);
        let groups = |name: &str| here.groups.get(name).map_or(0, BTreeSet::len);
        assert_eq!(
            (groups(GROUP), groups("Projects"), groups("Drafts")),
            (1, 1, 1),
            "{}: {here:?}",
            m.name
        );
        let parent_of = |name: &str| s.groups[&group_named(m, name)].parent_id.clone();
        assert_eq!(
            parent_of("Projects"),
            Some(group_named(m, GROUP)),
            "{}",
            m.name
        );
        assert_eq!(
            parent_of("Drafts"),
            Some(group_named(m, "Projects")),
            "{}",
            m.name
        );
        let urls = |name: &str| -> BTreeSet<&str> {
            s.groups[&group_named(m, name)]
                .tab_ids
                .iter()
                .map(|id| s.tabs[id].url.as_str())
                .collect()
        };
        assert!(urls("Projects").contains(extra), "{}: {here:?}", m.name);
        assert!(urls("Drafts").contains(deep), "{}: {here:?}", m.name);
        assert_eq!(
            here.pins.values().map(BTreeSet::len).sum::<usize>(),
            4,
            "{}: {here:?}",
            m.name
        );
    }
}

#[test]
fn a_page_in_a_nested_group_never_takes_the_place_of_the_same_page_one_level_up() {
    let (work, page) = ("https://work.example/", "https://page.example/");
    let (a, b, _folder) = joined(
        |a| pinned_group(a, GROUP, &[work, page]),
        |b| {
            pinned_group(b, GROUP, &[work]);
            pinned_group(b, "Projects", &[page]);
            nest_under(b, "Projects", GROUP);
        },
    );
    for m in [&b, &a] {
        let s = m.store.snapshot();
        let here = area(&s);
        let groups = |name: &str| here.groups.get(name).map_or(0, BTreeSet::len);
        assert_eq!(
            (groups(GROUP), groups("Projects")),
            (1, 1),
            "{}: {here:?}",
            m.name
        );
        let projects = &s.groups[&group_named(m, "Projects")];
        assert_eq!(
            projects.parent_id,
            Some(group_named(m, GROUP)),
            "{}",
            m.name
        );
        let inside: Vec<&str> = projects
            .tab_ids
            .iter()
            .map(|id| s.tabs[id].url.as_str())
            .collect();
        assert_eq!(inside, [page], "{}: {here:?}", m.name);
        assert_eq!(here.pins[page].len(), 2, "{}: {here:?}", m.name);
    }
}
