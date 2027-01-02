use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::sync::Arc;

use state::actions::{Action, GroupPatch, NewTab, PageUpdate, ProfilePatch};
use state::model::{Orientation, TabPin};
use state::pin_share::holder_of_page;
use state::settings::SettingsPatch;
use state::tabs::Tab;
use state::{ProfileId, TabId, WindowId};

use super::open_tabs::closed_open_tabs;
use super::pinned_members;
use crate::store::{Durable, RealFs};
use crate::tests::{Mac, mac_with_fs, open_win, pstr, tmp};

const MAIL: &str = "https://mail.example/";
const NEXT: &str = "https://mail.example/next";
const FRONT: &str = "https://front.example/";
const INBOX: &str = "https://mail.example/inbox/42";
const OTHER: &str = "https://other.example/";
const ELSE: &str = "https://else.example/";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    TopApp,
    Row,
    Folder,
}

const KINDS: [Kind; 3] = [Kind::TopApp, Kind::Row, Kind::Folder];

#[derive(Clone, Copy, Debug, PartialEq)]
enum OpenTabs {
    OnBeforeUnpinning,
    OnAfterUnpinning,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    Close,
    PinAgain,
    Navigate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SecondWindow {
    FirstOpened,
    SecondOpened,
    BothOpened,
    SecondThenFirst,
}

#[derive(Debug, PartialEq)]
struct Mail {
    id: TabId,
    key: String,
    window: WindowId,
    url: String,
    pinned: bool,
    has_page: bool,
    shown: bool,
}

struct Unflushed(RealFs);

impl Durable for Unflushed {
    fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn read_regular(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        self.0.read_regular(path)
    }
    fn read_up_to(&self, path: &Path, cap: u64) -> io::Result<Option<Vec<u8>>> {
        self.0.read_up_to(path, cap)
    }
    fn present(&self, path: &Path) -> io::Result<bool> {
        self.0.present(path)
    }
    fn list(&self, dir: &Path) -> io::Result<Vec<String>> {
        self.0.list(dir)
    }
    fn exists(&self, path: &Path) -> bool {
        self.0.exists(path)
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.0.create_dir(path)
    }
    fn write_tmp(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.0.write_tmp(path, bytes)
    }
    fn fsync(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.0.rename(from, to)
    }
    fn fsync_dir(&self, _dir: &Path) -> io::Result<()> {
        Ok(())
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        self.0.remove(path)
    }
    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        self.0.remove_dir_all(path)
    }
    fn lock(&self, path: &Path) -> io::Result<Box<dyn Send + Sync>> {
        self.0.lock(path)
    }
    fn ubiquitous(&self, dir: &Path) -> bool {
        self.0.ubiquitous(dir)
    }
}

fn profile() -> ProfileId {
    ProfileId::new("default")
}

fn act(m: &Mac, action: Action) {
    let before = m.store.snapshot();
    m.store.dispatch(action).unwrap();
    let after = m.store.snapshot();
    m.engine.note_pin_choices(&before, &after);
    let closes = closed_open_tabs(&before.tab_diff_snapshot(), &after, false);
    m.engine.record_open_tab_closes(&closes);
}

fn sync(macs: &[Mac], first: usize) {
    for _ in 0..3 {
        for n in 0..macs.len() {
            macs[(first + n) % macs.len()].cycles(1);
        }
    }
}

fn window_of(m: &Mac) -> WindowId {
    let shown = m
        .store
        .snapshot()
        .main_window_for(Some(&profile()))
        .cloned();
    shown.unwrap_or_else(|| open_win(&m.store, &profile(), Some(FRONT)))
}

fn open_in_front(m: &Mac, url: &str) -> TabId {
    let window = window_of(m);
    let tab = NewTab {
        url: Some(url.into()),
        ..NewTab::default()
    };
    let made = m.store.dispatch(Action::NewTab { window, tab }).unwrap();
    made.tab.unwrap()
}

fn pin_as(tab: TabId, kind: Kind) -> Action {
    match kind {
        Kind::Folder => Action::GroupTabs {
            tabs: vec![tab],
            name: "Work".into(),
            pinned: true,
        },
        Kind::Row => Action::SetPin {
            tab,
            pin: Some(TabPin::Row),
        },
        Kind::TopApp => Action::SetPin {
            tab,
            pin: Some(TabPin::TILE),
        },
    }
}

fn mail(m: &Mac) -> Vec<Mail> {
    let s = m.store.snapshot();
    let members = pinned_members(&s);
    let mine = s.tabs.values().filter(|t| t.profile_id == profile());
    mine.filter(|t| t.url.starts_with(MAIL))
        .map(|t| Mail {
            id: t.id.clone(),
            key: t.pin_key().to_owned(),
            window: t.window_id.clone(),
            url: t.url.clone(),
            pinned: t.pin.is_some() || members.contains(&t.id),
            has_page: t.page.has_page(),
            shown: s.windows[&t.window_id]
                .active_tab_ids
                .values()
                .any(|id| *id == t.id),
        })
        .collect()
}

fn mail_tab(m: &Mac) -> TabId {
    let mut found = mail(m);
    found.sort_by_key(|t| !t.has_page);
    found.first().expect("Mail is here").id.clone()
}

fn show(m: &Mac, tab: TabId) {
    act(m, Action::ActivateTab { tab: tab.clone() });
    let update = PageUpdate {
        url: Some(MAIL.into()),
        ..PageUpdate::default()
    };
    act(m, Action::UpdatePage { tab, update });
}

fn unpin(m: &Mac, kind: Kind) {
    let tab = mail_tab(m);
    let action = match kind {
        Kind::Folder => Action::RemoveFromGroups { tabs: vec![tab] },
        Kind::TopApp | Kind::Row => Action::SetPin { tab, pin: None },
    };
    act(m, action);
}

fn switch_open_tabs_on(macs: &[Mac]) {
    for m in macs {
        let patch = ProfilePatch {
            sync_tabs: Some(true),
            ..ProfilePatch::default()
        };
        let action = Action::UpdateProfile {
            profile: profile(),
            patch,
        };
        act(m, action);
        assert!(m.engine.set_open_tabs_synced(&profile(), true));
        sync(macs, 0);
    }
}

fn computers(count: usize, shared: bool) -> Vec<Mac> {
    let named = |n| mac_with_fs(&format!("pc-{n}"), Arc::new(Unflushed(RealFs)));
    let macs: Vec<Mac> = (0..count).map(named).collect();
    for m in &macs {
        if shared {
            let patch = SettingsPatch::new().set("shareTabsAcrossWindows", true);
            let from_sync = false;
            act(m, Action::UpdateSettings { patch, from_sync });
        }
        window_of(m);
    }
    macs
}

fn join(macs: &[Mac]) -> tempfile::TempDir {
    let folder = tmp();
    let path = pstr(folder.path());
    macs[0].engine.turn_on(&path).unwrap();
    macs[0].cycles(2);
    for m in &macs[1..] {
        m.engine.enter_phrase(&path, &macs[0].words()).unwrap();
    }
    sync(macs, 1);
    folder
}

fn joined(kind: Kind, had: &[bool], shared: bool) -> (Vec<Mac>, tempfile::TempDir) {
    let macs = computers(had.len(), shared);
    for (m, had) in macs.iter().zip(had) {
        if *had {
            let tab = open_in_front(m, MAIL);
            act(m, pin_as(tab, kind));
        }
    }
    let folder = join(&macs);
    for m in &macs {
        let pins: Vec<bool> = mail(m).iter().map(|t| t.pinned).collect();
        assert_eq!(pins, [true], "{kind:?} {had:?}: one Mail pin on {}", m.name);
    }
    (macs, folder)
}

fn agreed_open_tabs(macs: &[Mac], shared: bool, case: &str) -> BTreeSet<String> {
    let mut agreed: Option<BTreeSet<String>> = None;
    for m in macs {
        let (name, found) = (&m.name, mail(m));
        let mut uses: BTreeMap<(Option<&WindowId>, &str), usize> = BTreeMap::new();
        for t in &found {
            assert!(!t.pinned, "{case}: still pinned on {name}: {found:#?}");
            let within = shared.then_some(&t.window);
            *uses.entry((within, &t.key)).or_default() += 1;
        }
        assert!(
            uses.values().all(|n| *n == 1),
            "{case}: two tabs with one key on {name}: {found:#?}"
        );
        let keys: BTreeSet<String> = found.iter().map(|t| t.key.clone()).collect();
        let first = agreed.get_or_insert_with(|| keys.clone());
        assert_eq!(*first, keys, "{case}: {name} has other tabs");
    }
    agreed.unwrap_or_default()
}

fn one_open_tab_after_unpinning(kind: Kind) {
    let both: [usize; 2] = [0, 1];
    let starts = [
        (true, [true, true], 0),
        (true, [true, true], 1),
        (false, [true, true], 0),
        (true, [true, false], 1),
        (true, [false, true], 0),
        (true, [false, false], 1),
    ];
    for (b_had, opened, first) in starts {
        for unpinners in [&both[..1], &both[1..], &both[..]] {
            for switch in [OpenTabs::OnBeforeUnpinning, OpenTabs::OnAfterUnpinning] {
                let case = format!(
                    "{kind:?}, B had it {b_had}, unpinned on {unpinners:?}, \
                     opened {opened:?}, {switch:?}, {first} syncs first"
                );
                let (macs, _folder) = joined(kind, &[true, b_had], false);
                if switch == OpenTabs::OnBeforeUnpinning {
                    switch_open_tabs_on(&macs);
                }
                for (m, opened) in macs.iter().zip(opened) {
                    if opened {
                        show(m, mail_tab(m));
                    }
                }
                sync(&macs, first);
                for n in unpinners {
                    unpin(&macs[*n], kind);
                }
                sync(&macs, first);
                if switch == OpenTabs::OnAfterUnpinning {
                    switch_open_tabs_on(&macs);
                    sync(&macs, first);
                }
                let tabs = agreed_open_tabs(&macs, false, &case);
                assert_eq!(tabs.len(), 1, "{case}: {tabs:?}");
            }
        }
    }
}

#[test]
fn unpinning_a_matched_top_app_leaves_one_open_tab_on_each_computer() {
    one_open_tab_after_unpinning(Kind::TopApp);
}

#[test]
fn unpinning_a_matched_pinned_row_leaves_one_open_tab_on_each_computer() {
    one_open_tab_after_unpinning(Kind::Row);
}

#[test]
fn unpinning_a_matched_folder_tab_leaves_one_open_tab_on_each_computer() {
    one_open_tab_after_unpinning(Kind::Folder);
}

#[test]
fn the_tab_left_after_unpinning_closes_pins_and_navigates_as_one_tab() {
    for kind in KINDS {
        for unpinner in [0, 1] {
            for on in [0, 1] {
                for then in [Then::Close, Then::PinAgain, Then::Navigate] {
                    let case = format!("{kind:?}, unpinned on {unpinner}, {then:?} on {on}");
                    let (macs, _folder) = joined(kind, &[true, true], false);
                    switch_open_tabs_on(&macs);
                    for m in &macs {
                        show(m, mail_tab(m));
                    }
                    sync(&macs, 0);
                    unpin(&macs[unpinner], kind);
                    sync(&macs, unpinner);
                    assert_eq!(agreed_open_tabs(&macs, false, &case).len(), 1, "{case}");
                    let (here, there) = (&macs[on], &macs[1 - on]);
                    match then {
                        Then::Close => {
                            let action = Action::CloseTabs {
                                tabs: vec![mail_tab(here)],
                                last_closes_window: false,
                            };
                            act(here, action);
                            sync(&macs, on);
                            sync(&macs, 1 - on);
                            assert_eq!([mail(here), mail(there)], [vec![], vec![]], "{case}");
                        }
                        Then::PinAgain => {
                            act(here, pin_as(mail_tab(here), kind));
                            sync(&macs, on);
                            sync(&macs, 1 - on);
                            for m in &macs {
                                let pins: Vec<bool> = mail(m).iter().map(|t| t.pinned).collect();
                                assert_eq!(pins, [true], "{case}: {}", m.name);
                            }
                        }
                        Then::Navigate => {
                            let followed = mail_tab(there);
                            open_in_front(there, FRONT);
                            let tabs = vec![followed.clone()];
                            act(there, Action::SleepTabs { tabs });
                            let update = PageUpdate {
                                url: Some(NEXT.into()),
                                ..PageUpdate::default()
                            };
                            let tab = mail_tab(here);
                            act(here, Action::UpdatePage { tab, update });
                            sync(&macs, on);
                            assert_eq!(agreed_open_tabs(&macs, false, &case).len(), 1, "{case}");
                            let shown = mail(there);
                            let pages: Vec<(&TabId, &str)> =
                                shown.iter().map(|t| (&t.id, t.url.as_str())).collect();
                            assert_eq!(pages, [(&followed, NEXT)], "{case}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn three_computers_that_had_the_pin_keep_one_open_tab_each() {
    for kind in KINDS {
        for unpinner in 0..3 {
            let case = format!("{kind:?}, unpinned on {unpinner}");
            let (macs, _folder) = joined(kind, &[true; 3], false);
            switch_open_tabs_on(&macs);
            for m in &macs {
                show(m, mail_tab(m));
            }
            sync(&macs, 0);
            unpin(&macs[unpinner], kind);
            sync(&macs, unpinner);
            sync(&macs, 0);
            let tabs = agreed_open_tabs(&macs, false, &case);
            assert_eq!(tabs.len(), 1, "{case}: {tabs:?}");
        }
    }
}

fn copies_in_a_second_window(kind: Kind, shared: bool) {
    let layouts = [
        SecondWindow::FirstOpened,
        SecondWindow::SecondOpened,
        SecondWindow::BothOpened,
        SecondWindow::SecondThenFirst,
    ];
    for b_had in [true, false] {
        for layout in layouts {
            for unpinner in [0, 1] {
                let case = format!(
                    "{kind:?}, shared {shared}, B had it {b_had}, {layout:?}, \
                     unpinned on {unpinner}"
                );
                let (macs, _folder) = joined(kind, &[true, b_had], shared);
                switch_open_tabs_on(&macs);
                let (a, b) = (&macs[0], &macs[1]);
                show(a, mail_tab(a));
                let first = window_of(b);
                let second = open_win(&b.store, &profile(), Some(FRONT));
                let opened = match layout {
                    SecondWindow::FirstOpened => vec![&first],
                    SecondWindow::SecondOpened => vec![&second],
                    SecondWindow::BothOpened => vec![&first, &second],
                    SecondWindow::SecondThenFirst => vec![&second, &first],
                };
                for window in opened {
                    show(b, mail_in(b, window).id);
                }
                sync(&macs, 0);
                let before = mail(b);
                let holder = before.iter().find(|t| t.has_page).expect("an open page");
                let showing = before.iter().filter(|t| t.has_page || t.shown).count();
                unpin(&macs[unpinner], kind);
                let local = mail(&macs[unpinner]).into_iter().map(|t| t.key);
                let local: BTreeSet<String> = local.collect();
                sync(&macs, unpinner);
                sync(&macs, 0);
                if unpinner == 1 {
                    for m in &macs {
                        let keys: BTreeSet<String> = mail(m).into_iter().map(|t| t.key).collect();
                        assert_eq!(keys, local, "{case}: sync changed what B left open");
                    }
                    continue;
                }
                let tabs = agreed_open_tabs(&macs, shared, &case);
                let expected = if shared { 1 } else { showing };
                assert_eq!(tabs.len(), expected, "{case}: {tabs:?}");
                let kept = mail(b).into_iter().find(|t| t.id == holder.id);
                let kept = kept.expect("the open page stays").key;
                assert_eq!(kept, mail(a)[0].key, "{case}: the open page lost its key");
            }
        }
    }
}

fn second_window(m: &Mac) -> (WindowId, WindowId) {
    let first = window_of(m);
    let second = open_win(&m.store, &profile(), Some(FRONT));
    (first, second)
}

fn show_front(m: &Mac, window: &WindowId) {
    let s = m.store.snapshot();
    let mut listed = s.windows[window].tab_ids.iter();
    let front = listed.find(|id| s.tabs[*id].url == FRONT);
    let tab = front.expect("the front page").clone();
    act(m, Action::ActivateTab { tab });
}

fn mail_in(m: &Mac, window: &WindowId) -> Mail {
    let found = mail(m).into_iter().find(|t| t.window == *window);
    found.expect("a copy in each window")
}

#[test]
fn a_page_asleep_in_a_second_window_stays_open_when_unpinned_elsewhere() {
    for kind in [Kind::Row, Kind::Folder] {
        let (macs, _folder) = joined(kind, &[true, true], false);
        let b = &macs[1];
        show_front(b, &window_of(b));
        let (first, second) = second_window(b);
        show(b, mail_in(b, &second).id);
        let tab = mail_in(b, &second).id;
        let update = PageUpdate {
            url: Some(INBOX.into()),
            ..PageUpdate::default()
        };
        act(b, Action::UpdatePage { tab, update });
        show_front(b, &second);
        let tabs = vec![mail_in(b, &second).id];
        act(b, Action::SleepTabs { tabs });
        act(b, Action::FocusWindow { window: first });
        sync(&macs, 0);
        let asleep = mail_in(b, &second);
        assert_eq!(
            (asleep.url.as_str(), asleep.has_page, asleep.shown),
            (INBOX, false, false),
            "{kind:?}"
        );
        let a = &macs[0];
        let tab = mail_tab(a);
        let update = PageUpdate {
            url: Some(NEXT.into()),
            ..PageUpdate::default()
        };
        act(a, Action::UpdatePage { tab, update });
        let tab = mail_tab(a);
        let title = Some("Post".into());
        act(a, Action::RenameTab { tab, title });
        sync(&macs, 0);
        unpin(&macs[0], kind);
        sync(&macs, 0);
        let left = mail(b).into_iter().find(|t| t.id == asleep.id);
        let left = left.unwrap_or_else(|| panic!("{kind:?}: the page is gone"));
        assert_eq!(
            (left.url.as_str(), left.pinned, left.key),
            (INBOX, false, asleep.key),
            "{kind:?}"
        );
    }
}

fn a_hidden_picture_goes_with_its_pin(kind: Kind, shared: bool) {
    for unpinner in [0, 1] {
        for switch in [false, true] {
            let case = format!("{kind:?}, shared {shared}, unpinned on {unpinner}, tabs {switch}");
            let (macs, _folder) = joined(kind, &[true, true], shared);
            if switch {
                switch_open_tabs_on(&macs);
            }
            let b = &macs[1];
            let (first, second) = second_window(b);
            show(b, mail_in(b, &second).id);
            show(b, mail_in(b, &first).id);
            let work = ProfileId::new("work");
            let action = Action::CreateProfileAs {
                id: work.clone(),
                name: "Work".into(),
                color: None,
                icon: None,
            };
            act(b, action);
            let action = Action::SwitchProfile {
                window: second.clone(),
                profile: work,
            };
            act(b, action);
            sync(&macs, 0);
            let hidden = mail_in(b, &second);
            let s = b.store.snapshot();
            assert!(
                holder_of_page(Some(&s.tabs[&hidden.id])).is_some(),
                "{case}"
            );
            assert!(hidden.shown && hidden.pinned, "{case}: {hidden:?}");
            let kept = mail_in(b, &first).id;
            unpin(&macs[unpinner], kind);
            sync(&macs, unpinner);
            sync(&macs, 0);
            let s = b.store.snapshot();
            let (stayed, others): (Vec<Mail>, Vec<Mail>) =
                mail(b).into_iter().partition(|t| t.id == kept);
            assert_eq!(stayed.len(), 1, "{case}: the open page is gone");
            let tabs: Vec<&Mail> = others
                .iter()
                .filter(|t| !shared || holder_of_page(Some(&s.tabs[&t.id])) != Some(&kept))
                .collect();
            assert!(tabs.is_empty(), "{case}: {tabs:#?}");
            assert_eq!(mail(&macs[0]).len(), 1, "{case}: {:#?}", mail(&macs[0]));
        }
    }
}

#[test]
fn a_hidden_picture_of_an_unpinned_row_does_not_stay_as_a_second_tab() {
    a_hidden_picture_goes_with_its_pin(Kind::Row, false);
}

#[test]
fn a_hidden_picture_of_an_unpinned_folder_tab_does_not_stay_as_a_second_tab() {
    a_hidden_picture_goes_with_its_pin(Kind::Folder, false);
}

#[test]
fn a_hidden_picture_of_an_unpinned_row_in_shared_windows_does_not_stay() {
    a_hidden_picture_goes_with_its_pin(Kind::Row, true);
}

#[test]
fn a_hidden_picture_of_an_unpinned_folder_tab_in_shared_windows_does_not_stay() {
    a_hidden_picture_goes_with_its_pin(Kind::Folder, true);
}

#[test]
fn an_unopened_split_copy_unpinned_elsewhere_does_not_come_back_as_a_second_tab() {
    for b_had in [true, false] {
        let (macs, _folder) = joined(Kind::Row, &[true, b_had], false);
        let (a, b) = (&macs[0], &macs[1]);
        let tab = open_in_front(a, OTHER);
        act(a, pin_as(tab, Kind::Row));
        sync(&macs, 0);
        switch_open_tabs_on(&macs);
        show_front(b, &window_of(b));
        let tabs = vec![mail_tab(b)];
        act(b, Action::SleepTabs { tabs });
        let (_, second) = second_window(b);
        let copy = mail_in(b, &second);
        let s = b.store.snapshot();
        let mut listed = s.windows[&second].tab_ids.iter();
        let other = listed.find(|id| s.tabs[*id].url == OTHER).expect("Other");
        let pages = s.tabs.values().filter(|t| t.url == MAIL || t.url == OTHER);
        let opened: Vec<&Arc<Tab>> = pages.filter(|t| t.page.has_page()).collect();
        assert!(opened.is_empty(), "B had it {b_had}: {opened:?}");
        let tabs = vec![copy.id.clone(), other.clone()];
        let orientation = Orientation::Horizontal;
        act(b, Action::SplitTabs { tabs, orientation });
        let split = b.store.snapshot().split_of(copy.id.as_str()).is_some();
        assert!(split, "B had it {b_had}");
        sync(&macs, 0);
        unpin(a, Kind::Row);
        sync(&macs, 0);
        sync(&macs, 1);
        let case = format!("B had it {b_had}");
        let tabs = agreed_open_tabs(&macs, false, &case);
        assert_eq!(tabs.len(), 1, "{case}: {tabs:?}");
    }
}

type Pages = BTreeSet<(String, String)>;

fn in_a_regular_folder(m: &Mac, pages: &[&str], nested: bool, shared: bool, case: &str) -> Pages {
    let s = m.store.snapshot();
    let name = &m.name;
    let mut found = Pages::new();
    let mut uses = BTreeSet::new();
    for t in s.tabs.values() {
        if !pages.contains(&t.url.as_str()) {
            continue;
        }
        let holds = s.groups.values().filter(|g| g.tab_ids.contains(&t.id));
        let holds: BTreeSet<(&str, bool)> = holds.map(|g| (g.name.as_str(), g.pinned)).collect();
        let inner = (nested && t.url == OTHER).then_some(("Inner", false));
        let expected = inner.into_iter().chain([("Work", false)]).collect();
        assert_eq!(holds, expected, "{case}: {} on {name}", t.url);
        assert!(t.pin.is_none(), "{case}: {} still pinned on {name}", t.url);
        assert_eq!(t.pinned_url, None, "{case}: {} on {name}", t.url);
        let once = uses.insert((t.pin_key(), shared.then_some(&t.window_id)));
        assert!(once, "{case}: two tabs with one key on {name}: {}", t.url);
        found.insert((t.url.clone(), t.pin_key().to_owned()));
    }
    for g in s.groups.values().filter(|g| g.name == "Inner") {
        let parent = g.parent_id.as_ref().map(|p| s.groups[p].name.as_str());
        assert_eq!(parent, Some("Work"), "{case}: Inner on {name}");
    }
    found
}

fn unpin_folder_of_mail(m: &Mac) {
    let mail = mail_tab(m);
    let s = m.store.snapshot();
    let mut folders = s.groups.values();
    let folder = folders.find(|g| g.pinned && g.tab_ids.contains(&mail));
    let group = folder.expect("the pinned folder").id.clone();
    let patch = GroupPatch {
        pinned: Some(false),
        ..GroupPatch::default()
    };
    act(m, Action::UpdateGroup { group, patch });
}

fn unpinning_the_whole_folder_keeps_it(pages: &[&str], nested: bool, shared: bool) {
    for b_had in [true, false] {
        for in_second_window in [false, true] {
            for unpinner in [0, 1] {
                let case = format!(
                    "{} pages, nested {nested}, shared {shared}, B had it {b_had}, second window \
                     {in_second_window}, unpinned on {unpinner}",
                    pages.len()
                );
                let macs = computers(2, shared);
                for (m, had) in macs.iter().zip([true, b_had]) {
                    if had {
                        let tabs = pages.iter().map(|page| open_in_front(m, page));
                        let tabs: Vec<TabId> = tabs.collect();
                        let inner = tabs.last().cloned().filter(|_| nested);
                        let name = "Work".into();
                        let pinned = true;
                        act(m, Action::GroupTabs { tabs, name, pinned });
                        if let Some(tab) = inner {
                            let tabs = vec![tab];
                            let name = "Inner".into();
                            act(m, Action::GroupTabs { tabs, name, pinned });
                        }
                    }
                }
                let _folder = join(&macs);
                switch_open_tabs_on(&macs);
                let (a, b) = (&macs[0], &macs[1]);
                show(a, mail_tab(a));
                if in_second_window {
                    show_front(b, &window_of(b));
                    let (_, second) = second_window(b);
                    show(b, mail_in(b, &second).id);
                }
                sync(&macs, 0);
                unpin_folder_of_mail(&macs[unpinner]);
                let left = in_a_regular_folder(&macs[unpinner], pages, nested, shared, &case);
                sync(&macs, unpinner);
                sync(&macs, 0);
                for m in &macs {
                    let found = in_a_regular_folder(m, pages, nested, shared, &case);
                    assert_eq!(found, left, "{case}: sync changed the folder on {}", m.name);
                }
                if unpinner == 0 || !in_second_window {
                    assert_eq!(left.len(), pages.len(), "{case}: {left:?}");
                }
            }
        }
    }
}

type Kept = BTreeSet<(String, String, bool, BTreeSet<(String, bool)>)>;

fn kept_pages(m: &Mac, case: &str) -> Kept {
    let s = m.store.snapshot();
    let members = pinned_members(&s);
    let mut found = Kept::new();
    let mut uses = BTreeSet::new();
    let pages = s.tabs.values().filter(|t| t.url == MAIL || t.url == OTHER);
    for t in pages {
        let once = uses.insert((t.pin_key(), &t.window_id));
        assert!(
            once,
            "{case}: two tabs with one key on {}: {}",
            m.name, t.url
        );
        let holds = s.groups.values().filter(|g| g.tab_ids.contains(&t.id));
        let holds = holds.map(|g| (g.name.clone(), g.pinned)).collect();
        let pinned = t.pin.is_some() || members.contains(&t.id);
        found.insert((t.url.clone(), t.pin_key().to_owned(), pinned, holds));
    }
    found
}

#[derive(Clone, Copy)]
enum Step {
    UnpinFolder,
    TakeOut,
    Close,
    PinAsRow,
}

fn take(m: &Mac, step: Step) {
    let other = || {
        let s = m.store.snapshot();
        let found = s.tabs.values().find(|t| t.url == OTHER);
        found.expect("Other").id.clone()
    };
    match step {
        Step::UnpinFolder => unpin_folder_of_mail(m),
        Step::TakeOut => {
            let tabs = vec![other()];
            act(m, Action::RemoveFromGroups { tabs });
        }
        Step::Close => {
            let tabs = vec![other()];
            let last_closes_window = false;
            act(
                m,
                Action::CloseTabs {
                    tabs,
                    last_closes_window,
                },
            );
        }
        Step::PinAsRow => act(m, pin_as(other(), Kind::Row)),
    }
}

fn steps_taken_before_the_other_computer_syncs_stay(steps: &[Step], shared: bool) {
    let shapes = [(true, false), (true, true), (false, false), (false, true)];
    for (b_had, in_second_window) in shapes {
        let case = format!("B had it {b_had}, second window {in_second_window}");
        let macs = computers(2, shared);
        for m in macs.iter().take(1 + usize::from(b_had)) {
            let tabs = [MAIL, OTHER].map(|page| open_in_front(m, page)).to_vec();
            let name = "Work".into();
            let pinned = true;
            act(m, Action::GroupTabs { tabs, name, pinned });
        }
        let _folder = join(&macs);
        switch_open_tabs_on(&macs);
        let (a, b) = (&macs[0], &macs[1]);
        show(a, mail_tab(a));
        if in_second_window {
            show_front(b, &window_of(b));
            let (_, second) = second_window(b);
            show(b, mail_in(b, &second).id);
        }
        sync(&macs, 0);
        let s = a.store.snapshot();
        let other = s.tabs.values().find(|t| t.url == OTHER).expect("Other");
        let key = other.pin_key().to_owned();
        for step in steps {
            take(a, *step);
        }
        let mut left = kept_pages(a, &case);
        let closed = steps.iter().any(|step| matches!(step, Step::Close));
        if b_had && closed {
            let folder = (!shared).then(|| ("Work".to_owned(), false));
            let back = (OTHER.into(), key, false, folder.into_iter().collect());
            left.insert(back);
        }
        sync(&macs, 0);
        sync(&macs, 1);
        for m in &macs {
            let found = kept_pages(m, &case);
            assert_eq!(found, left, "{case}: {} differs from what A did", m.name);
        }
    }
}

#[test]
fn a_tab_closed_after_its_folder_was_unpinned_stays_closed() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::UnpinFolder, Step::Close], true);
}

#[test]
fn a_tab_taken_out_and_closed_before_its_folder_was_unpinned_stays_closed() {
    let steps = [Step::TakeOut, Step::Close, Step::UnpinFolder];
    steps_taken_before_the_other_computer_syncs_stay(&steps, true);
}

#[test]
fn a_tab_pinned_as_a_row_after_its_folder_was_unpinned_stays_one_pin() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::UnpinFolder, Step::PinAsRow], true);
}

#[test]
fn a_tab_taken_out_before_its_folder_was_unpinned_stays_out() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::TakeOut, Step::UnpinFolder], true);
}

#[test]
fn without_shared_tabs_a_closed_tab_comes_back_only_if_it_was_open() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::UnpinFolder, Step::Close], false);
}

#[test]
fn without_shared_tabs_a_taken_out_and_closed_tab_comes_back_only_if_it_was_open() {
    let steps = [Step::TakeOut, Step::Close, Step::UnpinFolder];
    steps_taken_before_the_other_computer_syncs_stay(&steps, false);
}

#[test]
fn a_tab_pinned_as_a_row_after_its_folder_was_unpinned_without_shared_tabs() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::UnpinFolder, Step::PinAsRow], false);
}

#[test]
fn a_tab_taken_out_before_its_folder_was_unpinned_stays_out_without_shared_tabs() {
    steps_taken_before_the_other_computer_syncs_stay(&[Step::TakeOut, Step::UnpinFolder], false);
}

#[test]
fn a_tab_moved_to_another_folder_while_its_folder_is_unpinned_is_in_one_folder() {
    for all_had in [true, false] {
        let case = format!("all had the folders {all_had}");
        let macs = computers(3, true);
        for m in macs.iter().take(if all_had { 3 } else { 1 }) {
            for (name, pages) in [("Work", vec![MAIL, OTHER]), ("Else", vec![ELSE])] {
                let tabs = pages.iter().map(|page| open_in_front(m, page)).collect();
                let name = name.into();
                let pinned = true;
                act(m, Action::GroupTabs { tabs, name, pinned });
            }
        }
        let _folder = join(&macs);
        switch_open_tabs_on(&macs);
        let (a, c) = (&macs[0], &macs[2]);
        show(a, mail_tab(a));
        sync(&macs, 0);
        unpin_folder_of_mail(a);
        let s = c.store.snapshot();
        let other = s.tabs.values().find(|t| t.url == OTHER).expect("Other");
        let folder = s.groups.values().find(|g| g.name == "Else");
        let group = folder.expect("Else").id.clone();
        let tabs = vec![other.id.clone()];
        act(c, Action::AddToGroup { group, tabs });
        for _ in 0..4 {
            for n in [0, 2, 1] {
                macs[n].cycles(1);
            }
        }
        let agreed = kept_pages(a, &case);
        for m in &macs {
            let found = kept_pages(m, &case);
            let folders: Vec<usize> = found.iter().map(|(_, _, _, holds)| holds.len()).collect();
            assert_eq!(folders, [1, 1], "{case}: {} has {found:?}", m.name);
            assert_eq!(found, agreed, "{case}: {} differs from A", m.name);
        }
    }
}

#[test]
fn a_computer_that_does_not_sync_tabs_makes_no_folder_from_their_records() {
    let macs = computers(2, false);
    for m in &macs {
        let tabs = vec![open_in_front(m, MAIL)];
        let name = "Work".into();
        let pinned = true;
        act(m, Action::GroupTabs { tabs, name, pinned });
    }
    let _folder = join(&macs);
    switch_open_tabs_on(&macs);
    let (a, b) = (&macs[0], &macs[1]);
    assert!(b.engine.set_type_synced("tabs", false));
    sync(&macs, 0);
    unpin_folder_of_mail(a);
    sync(&macs, 0);
    let s = b.store.snapshot();
    let folders: Vec<_> = s.groups.values().filter(|g| g.name == "Work").collect();
    assert!(folders.is_empty(), "{folders:?}");
}

#[test]
fn a_one_tab_folder_unpinned_whole_stays_a_folder() {
    unpinning_the_whole_folder_keeps_it(&[MAIL], false, false);
}

#[test]
fn a_two_tab_folder_unpinned_whole_stays_a_folder() {
    unpinning_the_whole_folder_keeps_it(&[MAIL, OTHER], false, false);
}

#[test]
fn a_shared_one_tab_folder_unpinned_whole_stays_a_folder() {
    unpinning_the_whole_folder_keeps_it(&[MAIL], false, true);
}

#[test]
fn a_shared_two_tab_folder_unpinned_whole_stays_a_folder() {
    unpinning_the_whole_folder_keeps_it(&[MAIL, OTHER], false, true);
}

#[test]
fn a_nested_folder_unpinned_whole_stays_nested() {
    unpinning_the_whole_folder_keeps_it(&[MAIL, OTHER], true, false);
}

#[test]
fn a_shared_nested_folder_unpinned_whole_stays_nested() {
    unpinning_the_whole_folder_keeps_it(&[MAIL, OTHER], true, true);
}

#[test]
fn an_unopened_top_app_copy_goes_from_a_second_window_that_holds_only_pins() {
    let macs = computers(2, false);
    let a = &macs[0];
    let tile = open_in_front(a, MAIL);
    act(a, pin_as(tile.clone(), Kind::TopApp));
    let row = open_in_front(a, OTHER);
    act(a, pin_as(row.clone(), Kind::Row));
    let _folder = join(&macs);
    let b = &macs[1];
    let (first, second) = second_window(b);
    let s = b.store.snapshot();
    let listed = &s.windows[&second].tab_ids;
    let at = |url: &str| listed.iter().find(|id| s.tabs[*id].url == url).cloned();
    let (mail, other, front) = (at(MAIL), at(OTHER), at(FRONT));
    let other = other.expect("Other");
    act(b, Action::ActivateTab { tab: other });
    let tabs = vec![front.expect("the front page")];
    let last_closes_window = false;
    act(
        b,
        Action::CloseTabs {
            tabs,
            last_closes_window,
        },
    );
    act(b, Action::FocusWindow { window: first });
    let mail = mail.expect("Mail");
    assert!(!b.store.snapshot().tabs[&mail].page.has_page());
    act(
        a,
        Action::SetPin {
            tab: tile,
            pin: None,
        },
    );
    act(
        a,
        Action::SetPin {
            tab: row,
            pin: None,
        },
    );
    sync(&macs, 0);
    let s = b.store.snapshot();
    let listed = &s.windows[&second].tab_ids;
    let urls: Vec<&str> = listed.iter().map(|id| s.tabs[id].url.as_str()).collect();
    assert_eq!(urls, [OTHER]);
}

#[test]
fn second_window_copies_of_an_unpinned_top_app_never_share_one_key() {
    copies_in_a_second_window(Kind::TopApp, false);
}

#[test]
fn second_window_copies_of_an_unpinned_pinned_row_never_share_one_key() {
    copies_in_a_second_window(Kind::Row, false);
}

#[test]
fn second_window_copies_of_an_unpinned_folder_tab_never_share_one_key() {
    copies_in_a_second_window(Kind::Folder, false);
}

#[test]
fn shared_window_copies_of_an_unpinned_top_app_stay_one_tab() {
    copies_in_a_second_window(Kind::TopApp, true);
}

#[test]
fn shared_window_copies_of_an_unpinned_pinned_row_stay_one_tab() {
    copies_in_a_second_window(Kind::Row, true);
}

#[test]
fn shared_window_copies_of_an_unpinned_folder_tab_stay_one_tab() {
    copies_in_a_second_window(Kind::Folder, true);
}
