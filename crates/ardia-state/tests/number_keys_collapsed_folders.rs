mod common;

use ardia_state::actions::Action;
use ardia_state::settings::SettingsPatch;
use ardia_state::{GroupId, TabId, WindowId};
use common::World;

struct Sidebar {
    w: World,
    win: WindowId,
    start: TabId,
    a: TabId,
    folder: Vec<TabId>,
    e: TabId,
    work: GroupId,
}

fn group_named(w: &World, name: &str) -> GroupId {
    w.state
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the group")
}

fn collapse(w: &mut World, group: &GroupId, collapsed: bool) {
    w.act(Action::UpdateGroup {
        group: group.clone(),
        patch: ardia_state::GroupPatch {
            collapsed: Some(collapsed),
            ..ardia_state::GroupPatch::default()
        },
    });
}

fn skip_collapsed_folders(w: &mut World, on: bool) {
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set("numberKeysSkipCollapsedFolders", on),
        from_sync: false,
    });
}

fn sidebar() -> Sidebar {
    let mut w = World::new();
    let win = w.open();
    let start = w.active(&win);
    let a = w.open_tab(&win, "https://a.example/");
    let folder: Vec<TabId> = ["b", "c", "d"]
        .iter()
        .map(|name| w.open_tab(&win, &format!("https://{name}.example/")))
        .collect();
    let e = w.open_tab(&win, "https://e.example/");
    w.act(Action::CreateGroup {
        tabs: folder.clone(),
        name: "Work".into(),
    });
    let work = group_named(&w, "Work");
    collapse(&mut w, &work, true);
    w.act(Action::ActivateTab { tab: start.clone() });
    Sidebar {
        w,
        win,
        start,
        a,
        folder,
        e,
        work,
    }
}

impl Sidebar {
    fn press_from(&self, from: &TabId, index: Option<usize>) -> TabId {
        let mut probe = World::from_state(self.w.state.clone());
        probe.act(Action::ActivateTab { tab: from.clone() });
        probe.act(Action::SelectTabAt {
            window: self.win.clone(),
            index,
        });
        probe.active(&self.win)
    }

    fn numbers_from(&self, from: &TabId) -> Vec<TabId> {
        (0..9).map(|i| self.press_from(from, Some(i))).collect()
    }
}

#[test]
fn by_default_a_collapsed_folder_takes_one_number() {
    let s = sidebar();
    let start = s.start.clone();
    let numbers = s.numbers_from(&start);
    assert_eq!(numbers[0], s.start);
    assert_eq!(numbers[1], s.a);
    assert!(s.folder.contains(&numbers[2]));
    assert_eq!(numbers[3], s.e);
}

#[test]
fn with_the_setting_on_a_collapsed_folder_takes_no_number() {
    let mut s = sidebar();
    skip_collapsed_folders(&mut s.w, true);
    let start = s.start.clone();
    let numbers = s.numbers_from(&start);
    assert_eq!(numbers[0], s.start);
    assert_eq!(numbers[1], s.a);
    assert_eq!(numbers[2], s.e);
    assert_eq!(numbers[3], s.start);
    assert_eq!(s.press_from(&start, None), s.e);
}

#[test]
fn with_the_setting_on_an_open_folder_still_numbers_every_tab() {
    let mut s = sidebar();
    skip_collapsed_folders(&mut s.w, true);
    let work = s.work.clone();
    collapse(&mut s.w, &work, false);
    let start = s.start.clone();
    let numbers = s.numbers_from(&start);
    let mut want = vec![s.start.clone(), s.a.clone()];
    want.extend(s.folder.iter().cloned());
    want.push(s.e.clone());
    assert_eq!(numbers[..want.len()], want[..]);
}

#[test]
fn with_the_setting_on_a_tab_shown_under_a_collapsed_folder_keeps_its_number() {
    let mut s = sidebar();
    skip_collapsed_folders(&mut s.w, true);
    let shown = s.folder[1].clone();
    let numbers = s.numbers_from(&shown);
    assert_eq!(numbers[0], s.start);
    assert_eq!(numbers[1], s.a);
    assert_eq!(numbers[2], shown);
    assert_eq!(numbers[3], s.e);
}

#[test]
fn with_the_setting_on_a_collapsed_folder_inside_an_open_one_takes_no_number() {
    let mut s = sidebar();
    skip_collapsed_folders(&mut s.w, true);
    let work = s.work.clone();
    collapse(&mut s.w, &work, false);
    let inner_tabs = s.folder[1..].to_vec();
    s.w.act(Action::GroupTabs {
        tabs: inner_tabs,
        name: "Inner".into(),
        pinned: false,
    });
    let inner = group_named(&s.w, "Inner");
    assert_eq!(s.w.state.groups[&inner].parent_id.as_ref(), Some(&work));
    collapse(&mut s.w, &inner, true);
    let start = s.start.clone();
    let numbers = s.numbers_from(&start);
    assert_eq!(numbers[0], s.start);
    assert_eq!(numbers[1], s.a);
    assert_eq!(numbers[2], s.folder[0]);
    assert_eq!(numbers[3], s.e);
}

#[test]
fn the_setting_leaves_ctrl_tab_stopping_at_a_collapsed_folder() {
    let mut s = sidebar();
    skip_collapsed_folders(&mut s.w, true);
    let a = s.a.clone();
    s.w.act(Action::ActivateTab { tab: a });
    s.w.act(Action::CycleTab {
        window: s.win.clone(),
        delta: 1,
    });
    assert!(s.folder.contains(&s.w.active(&s.win)));
}
