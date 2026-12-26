use super::SETTLE_EVERY_TAB;
use crate::actions::{Action, NewTab, Outcome};
use crate::ids::{GroupId, IdGen, TabId, WindowId};
use crate::model::{Orientation, TabPin};
use crate::settings::SettingsPatch;
use crate::state::BrowserState;
use crate::windows::WindowKind;
use rayon::prelude::*;

const TABS: usize = 4;
const SHAPES: usize = 8;

struct World {
    state: BrowserState,
    ids: IdGen,
}

impl World {
    fn act(&mut self, action: Action) -> Outcome {
        self.state
            .apply(action, 1_000, &self.ids)
            .expect("the setup applies")
    }

    fn window(&mut self, site: &str) -> (WindowId, Vec<TabId>) {
        let window = self
            .act(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some(format!("https://{site}.test/")),
                frame: None,
            })
            .window
            .expect("a window");
        for n in 1..TABS {
            self.act(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some(format!("https://{site}{n}.test/")),
                    ..NewTab::default()
                },
            });
        }
        let tabs = self.state.windows[&window].tab_ids.clone();
        (window, tabs)
    }

    fn arrange(&mut self, tabs: &[TabId], shape: usize) {
        let mut group = |range: std::ops::Range<usize>, pinned| {
            self.act(Action::GroupTabs {
                tabs: tabs[range].to_vec(),
                name: "Group".into(),
                pinned,
            });
        };
        match shape {
            1 => group(1..4, false),
            2 => {
                group(0..4, false);
                group(1..3, false);
            }
            3 => group(0..2, true),
            4 => {
                self.act(Action::SplitTabs {
                    tabs: tabs[1..3].to_vec(),
                    orientation: Orientation::Horizontal,
                });
            }
            5 => {
                self.act(Action::PinTabs {
                    tabs: tabs[..2].to_vec(),
                    pin: Some(TabPin::Row),
                });
            }
            6 => {
                self.act(Action::PinTabs {
                    tabs: tabs[..1].to_vec(),
                    pin: Some(TabPin::Row),
                });
                self.act(Action::GroupTabs {
                    tabs: tabs[1..].to_vec(),
                    name: "Group".into(),
                    pinned: true,
                });
                self.act(Action::SplitTabs {
                    tabs: vec![tabs[0].clone(), tabs[TABS - 1].clone()],
                    orientation: Orientation::Horizontal,
                });
            }
            7 => {
                group(0..TABS, true);
                group(1..TABS, true);
                self.act(Action::SplitTabs {
                    tabs: tabs[1..3].to_vec(),
                    orientation: Orientation::Horizontal,
                });
            }
            _ => {}
        }
    }
}

fn applied(
    state: &BrowserState,
    actions: impl IntoIterator<Item = Action>,
) -> (BrowserState, bool) {
    let mut state = state.clone();
    let ids = IdGen::with_launch("run");
    let mut ok = true;
    for action in actions {
        ok &= state.apply(action, 2_000, &ids).is_ok();
    }
    (state, ok)
}

fn assert_same(
    (batched, batched_ok): &(BrowserState, bool),
    (single, single_ok): &(BrowserState, bool),
    case: &str,
) {
    assert_eq!(batched_ok, single_ok, "{case}");
    assert_eq!(batched.windows, single.windows, "{case}");
    assert_eq!(batched.tabs, single.tabs, "{case}");
    assert_eq!(batched.groups, single.groups, "{case}");
    assert_eq!(batched.splits, single.splits, "{case}");
    assert_eq!(batched.closed, single.closed, "{case}");
}

fn check_against_settling_every_tab(state: &BrowserState, action: &Action, case: &str) {
    let batched = applied(state, [action.clone()]);
    SETTLE_EVERY_TAB.set(true);
    let single = applied(state, [action.clone()]);
    SETTLE_EVERY_TAB.set(false);
    assert_same(&batched, &single, &format!("{case}: {action:?}"));
}

fn every_world(check: impl Fn(&World, &str, &[TabId], &WindowId, &[TabId]) + Sync) {
    (0..2 * SHAPES * SHAPES).into_par_iter().for_each(|n| {
        let (shared, from, to) = (n % 2 == 1, n / 2 % SHAPES, n / 2 / SHAPES);
        let mut world = World {
            state: BrowserState::default(),
            ids: IdGen::with_launch("world"),
        };
        world.act(Action::UpdateSettings {
            patch: SettingsPatch::new().set("shareTabsAcrossWindows", shared),
            from_sync: false,
        });
        let (home, tabs) = world.window("a");
        world.arrange(&tabs, from);
        let (target, tabs) = world.window("b");
        world.arrange(&tabs[tabs.len() - TABS..], to);
        let source = world.state.windows[&home].tab_ids.clone();
        let landing = world.state.windows[&target].tab_ids.clone();
        let case = format!("shared={shared} from={from} to={to}");
        check(&world, &case, &source, &target, &landing);
    });
}

fn chosen(tabs: &[TabId], mask: u32) -> Vec<TabId> {
    let picked = tabs.iter().enumerate().filter(|(n, _)| mask & 1 << n != 0);
    picked.map(|(_, id)| id.clone()).collect()
}

#[test]
fn moving_tabs_together_lands_them_as_settling_after_every_tab_did() {
    every_world(|world, case, source, target, landing| {
        for mask in 1..1 << TABS {
            let tabs = chosen(&source[..TABS], mask);
            let backwards: Vec<TabId> = tabs.iter().rev().cloned().collect();
            for tabs in [tabs, backwards] {
                for before in std::iter::once(None).chain(landing.iter().cloned().map(Some)) {
                    let action = Action::MoveTabs {
                        tabs: tabs.clone(),
                        window: target.clone(),
                        before,
                    };
                    check_against_settling_every_tab(&world.state, &action, case);
                }
                let action = Action::TearOffTabs { tabs, frame: None };
                check_against_settling_every_tab(&world.state, &action, case);
            }
        }
        let groups: Vec<GroupId> = world.state.groups.keys().cloned().collect();
        for group in groups {
            for action in [
                Action::MoveGroupToWindow {
                    group: group.clone(),
                    window: target.clone(),
                },
                Action::DuplicateGroup { group },
            ] {
                check_against_settling_every_tab(&world.state, &action, case);
            }
        }
    });
}
