use std::cell::RefCell;

use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, GroupId, GroupPatch, PageUpdate, TabId};
use gpui::{Bounds, Hsla, Modifiers, Pixels, Point, TestAppContext, point, px};

use super::support::{Browser, InWindow, leak, send_and_park, setting};
use crate::msg::Msg;
use crate::primitives::fade_label::take_painted_labels;
use crate::sidebar::row_look::{SLEEPING_ICON_OPACITY, SLEEPING_TITLE_OPACITY};

const FULL: (f32, f32) = (1.0, 1.0);
const FADED: (f32, f32) = (SLEEPING_ICON_OPACITY, SLEEPING_TITLE_OPACITY);
const DIM_TITLE: (f32, f32) = (1.0, SLEEPING_TITLE_OPACITY);

struct Folders {
    browser: Browser,
    outer: GroupId,
    inner: GroupId,
    outer_tab: TabId,
    inner_tab: TabId,
    title_ink: f32,
    painted: RefCell<Vec<(Bounds<Pixels>, Hsla)>>,
}

fn group(browser: &Browser, cx: &mut TestAppContext, tabs: &[&TabId], name: &str) -> GroupId {
    browser.group_tabs(cx, tabs.iter().map(|t| (*t).clone()).collect(), name, false);
    browser.settle_rows(cx);
    browser
        .state()
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the group")
}

impl Folders {
    fn open(cx: &mut TestAppContext, appearance: &str) -> Folders {
        let browser = Browser::open(cx);
        browser.patch(cx, SettingsPatch::new().set("appearance", appearance));
        let inner_tab = browser.new_tab(cx, "https://inner.example/");
        let outer_tab = browser.new_tab(cx, "https://outer.example/");
        browser.new_tab(cx, "https://active.example/");
        let outer = group(&browser, cx, &[&inner_tab, &outer_tab], "Outer");
        let inner = group(&browser, cx, &[&inner_tab], "Inner");
        let parent = browser.state().groups[&inner].parent_id.clone();
        assert_eq!(parent.as_ref(), Some(&outer));
        let mut folders = Folders {
            browser,
            outer,
            inner,
            outer_tab,
            inner_tab,
            title_ink: 1.0,
            painted: RefCell::default(),
        };
        folders.title_ink = folders.look(cx, &folders.outer).1;
        folders.set_look(cx, true, false);
        folders
    }

    fn set_look(&self, cx: &mut TestAppContext, fade: bool, strike: bool) {
        self.browser.patch(
            cx,
            SettingsPatch::new()
                .set("fadeUnloadedTabs", fade)
                .set("strikeSleepingTabs", strike),
        );
    }

    fn sleep_all(&self, cx: &mut TestAppContext) {
        let tabs = vec![self.inner_tab.clone(), self.outer_tab.clone()];
        self.browser.sleep_tabs(cx, tabs);
    }

    fn chevron(&self, cx: &mut TestAppContext, folder: &GroupId) -> Bounds<Pixels> {
        self.browser
            .drawn(cx, leak(format!("group-chevron:{folder}")))
    }

    fn look(&self, cx: &mut TestAppContext, folder: &GroupId) -> (f32, f32) {
        let chevron = self.chevron(cx, folder);
        let mut painted = self.painted.borrow_mut();
        painted.extend(take_painted_labels());
        let title = painted
            .iter()
            .rev()
            .find(|(label, _)| {
                let middle = label.center();
                middle.x < chevron.left() && middle.y > chevron.top() && middle.y < chevron.bottom()
            })
            .map(|(_, ink)| ink.a / self.title_ink)
            .expect("the folder paints its title");
        let icon = cx.in_window(self.browser.handle.into(), |_, window, _| {
            let row = chevron.scale(window.scale_factor());
            window
                .rendered_scene()
                .groups
                .iter()
                .find(|layer| {
                    let middle = layer.bounds.center();
                    middle.x < row.left() && middle.y > row.top() && middle.y < row.bottom()
                })
                .map_or(1.0, |layer| layer.alpha)
        });
        (icon, title)
    }

    fn assert_look(
        &self,
        cx: &mut TestAppContext,
        folder: &GroupId,
        expected: (f32, f32),
        label: &str,
    ) {
        let drawn = self.look(cx, folder);
        assert!(
            (drawn.0 - expected.0).abs() < 1e-3 && (drawn.1 - expected.1).abs() < 1e-3,
            "{label}: drew icon and title at {drawn:?}, expected {expected:?}"
        );
    }
}

fn load(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    let url = browser.state().tab(tab.as_str()).expect("tab").url.clone();
    browser.update_page(
        cx,
        tab,
        PageUpdate {
            url: Some(url),
            loading: Some(true),
            ..Default::default()
        },
    );
}

fn point_at(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn a_folder_fades_until_a_tab_at_any_depth_loads(cx: &mut TestAppContext) {
    for appearance in ["light", "dark"] {
        let folders = Folders::open(cx, appearance);
        let Folders {
            browser,
            outer,
            inner,
            inner_tab,
            ..
        } = &folders;
        browser.sleep_tabs(cx, vec![inner_tab.clone()]);
        folders.assert_look(cx, inner, FADED, "its only tab asleep");
        folders.assert_look(cx, outer, FULL, "a loaded tab beside the nested folder");
        folders.sleep_all(cx);
        folders.assert_look(cx, outer, FADED, "every tab asleep");
        load(browser, cx, inner_tab);
        folders.assert_look(cx, inner, FULL, "its tab loading");
        folders.assert_look(cx, outer, FULL, "a nested tab loading");
    }
}

#[gpui::test]
fn a_faded_folder_shows_its_full_look_while_it_is_hovered(cx: &mut TestAppContext) {
    for icon in [None, Some("symbol:star.fill".to_owned())] {
        let folders = Folders::open(cx, "dark");
        let outer = &folders.outer;
        folders.browser.update_group(
            cx,
            outer,
            GroupPatch {
                icon: Some(icon),
                ..GroupPatch::default()
            },
        );
        folders.sleep_all(cx);
        folders.assert_look(cx, outer, FADED, "at rest");
        let over = folders.chevron(cx, outer).center();
        point_at(&folders.browser, cx, over);
        folders.assert_look(cx, outer, FULL, "hovered");
        folders.assert_look(cx, &folders.inner, FADED, "beside the hovered folder");
        point_at(&folders.browser, cx, point(px(900.), px(600.)));
        folders.assert_look(cx, outer, FADED, "after the hover");
    }
}

#[gpui::test]
fn folders_follow_the_sleeping_tabs_setting(cx: &mut TestAppContext) {
    let folders = Folders::open(cx, "dark");
    folders.sleep_all(cx);
    for (label, fade, strike, expected) in [
        ("Look normal", false, false, FULL),
        ("Dim title", false, true, DIM_TITLE),
        ("Fade icon and title", true, false, FADED),
    ] {
        folders.set_look(cx, fade, strike);
        folders.assert_look(cx, &folders.outer, expected, label);
    }
}

#[gpui::test]
fn a_folder_holding_the_open_tab_fades_once_another_tab_opens(cx: &mut TestAppContext) {
    let folders = Folders::open(cx, "dark");
    let outside = folders.browser.active();
    folders.sleep_all(cx);
    folders.browser.activate_tab(cx, &folders.inner_tab);
    let tabs = vec![folders.inner_tab.clone()];
    folders.browser.act(cx, Action::ForgetPages { tabs });
    folders.assert_look(cx, &folders.outer, FULL, "the open tab without a page");
    folders.browser.activate_tab(cx, &outside);
    folders.assert_look(cx, &folders.outer, FADED, "another tab open");
}

#[gpui::test]
fn a_blank_tab_keeps_its_folder_full_only_where_it_has_a_row(cx: &mut TestAppContext) {
    for (opens, has_row, expected) in [("commandBar", false, FADED), ("page", true, FULL)] {
        let folders = Folders::open(cx, "dark");
        let Folders { browser, outer, .. } = &folders;
        setting(browser, cx, "newTabOpens", opens);
        let outside = browser.active();
        folders.sleep_all(cx);
        send_and_park(browser, cx, Msg::NewTabInGroup(outer.clone()));
        let blank = browser.active();
        assert!(browser.state().groups[outer].tab_ids.contains(&blank));
        browser.activate_tab(cx, &outside);
        browser.settle_rows(cx);
        let row = browser.bounds(cx, leak(format!("tab-row:{blank}")));
        assert_eq!(row.is_some(), has_row, "{opens}: the blank tab's row");
        folders.assert_look(cx, outer, expected, opens);
    }
}
