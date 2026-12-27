use crate::common::{World, check_invariants};
use ardia_state::actions::{Action, GroupPatch, NewTab, PageUpdate};
use ardia_state::groups::TabGroup;
use ardia_state::ids::IdGen;
use ardia_state::model::Orientation;
use ardia_state::state::BrowserState;
use ardia_state::{GroupId, TabId, WindowId};
use std::collections::BTreeSet;

const LONGEST: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pin,
    Unpin,
    LoadNewTab,
    ClosePage,
    MovePageOut,
    Split,
    Unsplit,
}

const STEPS: [Step; 7] = [
    Step::Pin,
    Step::Unpin,
    Step::LoadNewTab,
    Step::ClosePage,
    Step::MovePageOut,
    Step::Split,
    Step::Unsplit,
];

struct Scene {
    w: World,
    windows: [WindowId; 2],
}

fn pin(group: &GroupId, pinned: bool) -> Action {
    Action::UpdateGroup {
        group: group.clone(),
        patch: GroupPatch {
            pinned: Some(pinned),
            ..GroupPatch::default()
        },
    }
}

fn load(tab: &TabId, url: String) -> Action {
    Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            url: Some(url),
            ..PageUpdate::default()
        },
    }
}

impl Scene {
    fn with_a_pinned_folder() -> Scene {
        let mut w = World::new();
        let windows = [w.open(), w.open()];
        w.set_setting("shareTabsAcrossWindows", true);
        let mut tabs = vec![
            w.act(Action::NewTab {
                window: windows[0].clone(),
                tab: NewTab::default(),
            })
            .tab
            .expect("a New Tab page"),
        ];
        for name in ["one", "two"] {
            tabs.push(w.open_tab(&windows[0], &format!("https://{name}.example/")));
        }
        w.act(Action::GroupTabs {
            tabs,
            name: "Folder".into(),
            pinned: true,
        });
        Scene { w, windows }
    }

    fn folders(&self, window: usize) -> Vec<&TabGroup> {
        let groups = self.w.state.groups.values();
        groups
            .filter(|g| g.window_id == self.windows[window])
            .map(|g| g.as_ref())
            .collect()
    }

    fn action(&self, step: Step, window: usize) -> Option<Action> {
        let s = &self.w.state;
        let folder = *self.folders(window).first()?;
        let is_blank = |t: &&TabId| s.tabs[*t].url.is_empty();
        let page = || folder.tab_ids.iter().find(|t| !is_blank(t)).cloned();
        let in_split = |t: &TabId| s.split_of(t.as_str()).is_some();
        Some(match step {
            Step::Pin if !folder.pinned => pin(&folder.id, true),
            Step::Unpin if folder.pinned => pin(&folder.id, false),
            Step::Pin | Step::Unpin => return None,
            Step::LoadNewTab => load(
                folder.tab_ids.iter().find(is_blank)?,
                format!("https://loaded{window}.example/"),
            ),
            Step::ClosePage => Action::CloseTabs {
                tabs: vec![page()?],
                last_closes_window: false,
            },
            Step::MovePageOut => Action::RemoveFromGroups {
                tabs: vec![page()?],
            },
            Step::Split => {
                let mut tabs = folder.tab_ids.clone();
                tabs.retain(|t| !in_split(t));
                tabs.truncate(2);
                if tabs.len() < 2 {
                    return None;
                }
                Action::SplitTabs {
                    tabs,
                    orientation: Orientation::Horizontal,
                }
            }
            Step::Unsplit => {
                let mut splits = s.splits.values();
                let split = splits.find(|v| v.window_id == self.windows[window])?;
                Action::Unsplit {
                    split: split.id.clone(),
                }
            }
        })
    }

    fn after(&self, step: Step, window: usize) -> Option<Scene> {
        let action = self.action(step, window)?;
        let mut w = World::from_state(self.w.state.clone());
        w.now = self.w.now + 1;
        w.ids = IdGen::with_launch(format!("step{}", w.now));
        w.try_act(action).ok()?;
        let windows = self.windows.clone();
        Some(Scene { w, windows })
    }

    fn folder_twice(&self, path: &[(Step, usize)]) -> Option<String> {
        let pinned_again = path.iter().any(|(step, _)| *step == Step::Pin);
        (0..2).find_map(|window| {
            let folders = self.folders(window);
            let keys: BTreeSet<_> = folders.iter().map(|g| (g.pinned, g.pin_key())).collect();
            let what = match (folders.len(), keys.len()) {
                (0 | 1, _) => return None,
                (folders, keys) if keys < folders => "one folder twice",
                _ if pinned_again => return None,
                _ => "two folders that look the same",
            };
            Some(format!("{what} in window {window}: {folders:?}"))
        })
    }

    fn holds_only_unshared_tabs(&self) -> bool {
        let s: &BrowserState = &self.w.state;
        let unshared = |t: &TabId| s.tabs[t].url.is_empty() || s.split_of(t.as_str()).is_some();
        let mut groups = s.groups.values();
        groups.any(|g| !g.pinned && g.tab_ids.iter().all(unshared))
    }
}

#[derive(Default)]
struct Seen {
    walked: usize,
    only_unshared: usize,
    broken: Vec<(Vec<(Step, usize)>, String)>,
}

fn walk(from: &Scene, path: &[(Step, usize)], seen: &mut Seen) {
    if path.len() == LONGEST {
        return;
    }
    for step in STEPS {
        for window in [0, 1] {
            let Some(next) = from.after(step, window) else {
                continue;
            };
            let mut path = path.to_vec();
            path.push((step, window));
            seen.walked += 1;
            seen.only_unshared += usize::from(next.holds_only_unshared_tabs());
            if let Some(said) = next.folder_twice(&path) {
                seen.broken.push((path, said));
                continue;
            }
            check_invariants(&next.w.state);
            walk(&next, &path, seen);
        }
    }
}

#[test]
fn every_mix_of_up_to_four_steps_keeps_a_folder_once_in_each_window() {
    let mut seen = Seen::default();
    walk(&Scene::with_a_pinned_folder(), &[], &mut seen);
    println!(
        "{} steps walked, {} with a folder of unshared tabs only",
        seen.walked, seen.only_unshared
    );
    seen.broken.sort_by_key(|(path, _)| path.len());
    let shortest: Vec<_> = seen.broken.iter().take(5).collect();
    assert!(
        shortest.is_empty(),
        "{} faults: {shortest:#?}",
        seen.broken.len()
    );
    assert!(seen.only_unshared > 0, "the walk meets the case at all");
}

#[test]
fn a_folder_left_with_its_new_tab_page_takes_the_next_page_in_every_window() {
    let mut scene = Scene::with_a_pinned_folder();
    for step in [
        Step::Unpin,
        Step::ClosePage,
        Step::ClosePage,
        Step::LoadNewTab,
    ] {
        scene = scene.after(step, 0).expect("the step works");
    }
    let loaded = "https://loaded0.example/";
    let mut keys = BTreeSet::new();
    for window in [0, 1] {
        let folders = scene.folders(window);
        assert_eq!(folders.len(), 1, "window {window}: {folders:?}");
        let mut urls = folders[0]
            .tab_ids
            .iter()
            .map(|t| &scene.w.state.tabs[t].url);
        assert!(urls.any(|url| url == loaded), "window {window}");
        keys.insert(folders[0].pin_key().to_owned());
    }
    assert_eq!(keys.len(), 1, "both windows show the same folder");
    check_invariants(&scene.w.state);
}
