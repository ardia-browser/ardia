use ardia_state::model::{TabLayout, TabPin};
use ardia_state::windows::WindowKind;
use ardia_state::{Action, TabId, WindowId};
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};

use super::support::{Browser, CLICK_REACH, leak};
use super::usage_sharing::sharing_on;
use crate::UiHost;

const UNLOAD_ALL: &str = "menu-tile-folder-unload";

fn pinned_folder(browser: &Browser, cx: &mut TestAppContext, urls: &[&str]) -> Vec<TabId> {
    let tabs: Vec<TabId> = urls.iter().map(|url| browser.new_tab(cx, url)).collect();
    for tab in &tabs {
        browser.set_pin(cx, tab, Some(TabPin::TILE));
    }
    browser.act(
        cx,
        Action::AddToTileFolder {
            tabs: tabs[1..].to_vec(),
            onto: tabs[0].clone(),
            before: None,
        },
    );
    tabs
}

fn resting_folder(cx: &mut TestAppContext) -> (Browser, Vec<TabId>, TabId) {
    let browser = Browser::open(cx);
    let outside = browser.active();
    let members = pinned_folder(
        &browser,
        cx,
        &[
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
        ],
    );
    browser.activate_tab(cx, &outside);
    browser.redraw(cx);
    for tab in &members {
        assert!(loaded(&browser, tab), "{tab:?} starts loaded");
    }
    (browser, members, outside)
}

fn loaded(browser: &Browser, tab: &TabId) -> bool {
    browser
        .state()
        .tab(tab.as_str())
        .is_some_and(|t| t.page.has_page())
}

fn folder_of(browser: &Browser, tab: &TabId) -> Option<String> {
    browser.state().tab(tab.as_str()).and_then(|t| {
        t.pin
            .as_ref()
            .and_then(TabPin::folder)
            .map(|f| f.id.clone())
    })
}

fn kept_in_one_folder(browser: &Browser, members: &[TabId]) {
    let folder = folder_of(browser, &members[0]).expect("still in its folder");
    for tab in members {
        assert_eq!(
            folder_of(browser, tab).as_ref(),
            Some(&folder),
            "{tab:?} stays a Top App in the folder"
        );
    }
}

fn panel_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.bounds(cx, "folder-panel").is_some()
}

fn member_row(tab: &TabId) -> &'static str {
    leak(format!("folder-member:{}", tab.as_str()))
}

fn at(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> Point<Pixels> {
    cx.executor().advance_clock(CLICK_REACH);
    browser.redraw(cx);
    let at = browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"))
        .center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
    at
}

fn click(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    let at = at(browser, cx, selector);
    let mut visual = browser.visual(cx);
    visual.simulate_click(at, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn press(
    browser: &Browser,
    cx: &mut TestAppContext,
    button: MouseButton,
    down: Point<Pixels>,
    up: Point<Pixels>,
) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(down, button, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_up(up, button, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn middle_click(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    let at = at(browser, cx, selector);
    press(browser, cx, MouseButton::Middle, at, at);
}

fn folder_menu(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) {
    let at = at(browser, cx, selector);
    press(browser, cx, MouseButton::Right, at, at);
    assert!(
        browser.bounds(cx, "context-menu").is_some(),
        "right-clicking the folder opens its menu"
    );
}

#[gpui::test]
fn a_middle_click_on_a_member_of_an_open_folder_closes_its_page_and_keeps_it_in_the_folder(
    cx: &mut TestAppContext,
) {
    let (browser, members, outside) = resting_folder(cx);
    click(&browser, cx, "folder-tile");
    assert!(panel_open(&browser, cx));
    middle_click(&browser, cx, member_row(&members[1]));
    assert!(
        !loaded(&browser, &members[1]),
        "a middle click closes the member's page, as on a loose Top App"
    );
    assert!(loaded(&browser, &members[0]) && loaded(&browser, &members[2]));
    kept_in_one_folder(&browser, &members);
    assert_eq!(browser.active(), outside);
    assert!(
        panel_open(&browser, cx),
        "the folder stays open for the next member"
    );
}

#[gpui::test]
fn a_middle_click_on_the_member_in_front_closes_it_like_close_tab(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    browser.activate_tab(cx, &members[0]);
    browser.redraw(cx);
    click(&browser, cx, leak(format!("tile:{}", members[0].as_str())));
    assert!(panel_open(&browser, cx));
    middle_click(&browser, cx, member_row(&members[0]));
    assert!(!loaded(&browser, &members[0]));
    assert_ne!(browser.active(), members[0], "the window moves off it");
    kept_in_one_folder(&browser, &members);
}

#[gpui::test]
fn a_middle_press_that_leaves_the_member_closes_nothing(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    click(&browser, cx, "folder-tile");
    let row = at(&browser, cx, member_row(&members[1]));
    let away = point(row.x + px(400.), row.y);
    press(&browser, cx, MouseButton::Middle, row, away);
    assert!(loaded(&browser, &members[1]));
}

#[gpui::test]
fn a_middle_press_whose_panel_closed_under_it_closes_nothing_once_the_panel_reopens(
    cx: &mut TestAppContext,
) {
    let (browser, members, _) = resting_folder(cx);
    click(&browser, cx, "folder-tile");
    let row = at(&browser, cx, member_row(&members[1]));
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(row, MouseButton::Middle, Modifiers::none());
    visual.run_until_parked();
    crate::sidebar::folders::close_folder_panel();
    browser.redraw(cx);
    assert!(!panel_open(&browser, cx));
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_up(row, MouseButton::Middle, Modifiers::none());
    visual.run_until_parked();
    click(&browser, cx, "folder-tile");
    let label = at(&browser, cx, "folder-panel-label");
    let row = at(&browser, cx, member_row(&members[1]));
    press(&browser, cx, MouseButton::Middle, label, row);
    assert!(panel_open(&browser, cx));
    assert!(
        loaded(&browser, &members[1]),
        "a release over the member pairs only with a press made in the panel showing it"
    );
}

#[gpui::test]
fn the_folder_menu_unloads_its_loaded_members_and_hides_once_none_are(cx: &mut TestAppContext) {
    let (browser, members, outside) = resting_folder(cx);
    browser.act(
        cx,
        Action::UnloadTopApp {
            tab: members[2].clone(),
        },
    );
    folder_menu(&browser, cx, "folder-tile");
    let sharing = sharing_on("tile-folder-unload");
    let _ = sharing.taken();
    browser.click(cx, UNLOAD_ALL);
    assert_eq!(
        sharing.take_one("top_apps_unloaded_from_menu"),
        2,
        "counted once per app it unloaded, like the Top App menu's Unload"
    );
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    kept_in_one_folder(&browser, &members);
    assert_eq!(browser.active(), outside);
    folder_menu(&browser, cx, "folder-tile");
    assert!(
        browser.bounds(cx, UNLOAD_ALL).is_none(),
        "a folder with nothing loaded offers no Unload"
    );
}

#[gpui::test]
fn unloading_a_folder_showing_its_member_moves_the_window_off_the_folder(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    browser.activate_tab(cx, &members[1]);
    browser.redraw(cx);
    click(&browser, cx, leak(format!("tile:{}", members[1].as_str())));
    let label = at(&browser, cx, "folder-panel-label");
    press(&browser, cx, MouseButton::Right, label, label);
    browser.click(cx, UNLOAD_ALL);
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    assert!(
        !members.contains(&browser.active()),
        "the window moves to a tab outside the folder"
    );
    kept_in_one_folder(&browser, &members);
}

#[gpui::test]
fn a_middle_click_on_a_resting_folder_unloads_every_member(cx: &mut TestAppContext) {
    let (browser, members, outside) = resting_folder(cx);
    middle_click(&browser, cx, "folder-tile");
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    kept_in_one_folder(&browser, &members);
    assert_eq!(browser.active(), outside);
    assert!(
        !panel_open(&browser, cx),
        "a middle click doesn't open the folder"
    );
}

#[gpui::test]
fn a_middle_click_on_the_folder_of_the_open_panel_leaves_the_next_click_opening_it(
    cx: &mut TestAppContext,
) {
    let (browser, members, _) = resting_folder(cx);
    click(&browser, cx, "folder-tile");
    assert!(panel_open(&browser, cx));
    middle_click(&browser, cx, "folder-tile");
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    assert!(!panel_open(&browser, cx));
    click(&browser, cx, "folder-tile");
    assert!(
        panel_open(&browser, cx),
        "the click after a middle click opens the folder"
    );
}

#[gpui::test]
fn a_middle_press_released_off_the_folder_unloads_nothing(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    let tile = at(&browser, cx, "folder-tile");
    let away = point(tile.x + px(400.), tile.y);
    press(&browser, cx, MouseButton::Middle, tile, away);
    press(&browser, cx, MouseButton::Middle, away, tile);
    for tab in &members {
        assert!(loaded(&browser, tab), "{tab:?} stays loaded");
    }
}

#[gpui::test]
fn a_middle_click_on_a_folder_in_the_tab_strip_unloads_every_member(cx: &mut TestAppContext) {
    let (browser, members, outside) = resting_folder(cx);
    browser.set_tab_layout(cx, TabLayout::Top);
    browser.settle_rows(cx);
    middle_click(&browser, cx, "strip-dock-folder");
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    kept_in_one_folder(&browser, &members);
    assert_eq!(browser.active(), outside);
}

#[gpui::test]
fn the_tab_strip_folder_menu_offers_unload_too(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    browser.set_tab_layout(cx, TabLayout::Top);
    browser.settle_rows(cx);
    folder_menu(&browser, cx, "strip-dock-folder");
    browser.click(cx, UNLOAD_ALL);
    for tab in &members {
        assert!(!loaded(&browser, tab), "{tab:?} is unloaded");
    }
    kept_in_one_folder(&browser, &members);
}

fn second_window(browser: &Browser) -> WindowId {
    browser
        .host
        .store()
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("a second window")
        .window
        .expect("its id")
}

fn pin_key(browser: &Browser, tab: &TabId) -> String {
    browser
        .state()
        .tab(tab.as_str())
        .expect("the member")
        .pin_key()
        .to_owned()
}

fn copy_in(browser: &Browser, window: &WindowId, key: &str) -> TabId {
    browser
        .state()
        .tabs
        .values()
        .find(|t| &t.window_id == window && t.pin_key() == key)
        .map(|t| t.id.clone())
        .expect("the Top App is shared into the window")
}

fn live_pages(browser: &Browser, key: &str) -> usize {
    browser
        .state()
        .tabs
        .values()
        .filter(|t| t.pin_key() == key && t.page.has_page())
        .count()
}

#[gpui::test]
fn unloading_a_folder_unloads_a_shared_member_whose_page_another_window_holds(
    cx: &mut TestAppContext,
) {
    let (browser, members, _) = resting_folder(cx);
    let keys: Vec<String> = members.iter().map(|t| pin_key(&browser, t)).collect();
    let other = second_window(&browser);
    let held = copy_in(&browser, &other, &keys[0]);
    browser.act(cx, Action::ActivateTab { tab: held });
    browser.redraw(cx);
    let here = copy_in(&browser, &browser.window, &keys[0]);
    assert!(
        ardia_state::pin_share::holder_of(&browser.state(), &here)
            .is_some_and(|holder| holder.window_id == other),
        "the other window holds the shared page"
    );
    assert_eq!(live_pages(&browser, &keys[0]), 1);
    middle_click(&browser, cx, "folder-tile");
    for key in &keys {
        assert_eq!(
            live_pages(&browser, key),
            0,
            "{key}'s page closes wherever it is held, as Unload does on a loose Top App"
        );
    }
    let here: Vec<TabId> = keys
        .iter()
        .map(|key| copy_in(&browser, &browser.window, key))
        .collect();
    kept_in_one_folder(&browser, &here);
}

#[gpui::test]
fn a_middle_click_on_a_shared_member_in_the_open_folder_closes_the_page_another_window_holds(
    cx: &mut TestAppContext,
) {
    let (browser, members, _) = resting_folder(cx);
    let keys: Vec<String> = members.iter().map(|t| pin_key(&browser, t)).collect();
    let other = second_window(&browser);
    let held = copy_in(&browser, &other, &keys[0]);
    browser.act(cx, Action::ActivateTab { tab: held });
    browser.redraw(cx);
    let here = copy_in(&browser, &browser.window, &keys[0]);
    assert_eq!(live_pages(&browser, &keys[0]), 1);
    click(&browser, cx, "folder-tile");
    middle_click(&browser, cx, member_row(&here));
    assert_eq!(live_pages(&browser, &keys[0]), 0);
    assert_eq!(live_pages(&browser, &keys[1]), 1);
    let here: Vec<TabId> = keys
        .iter()
        .map(|key| copy_in(&browser, &browser.window, key))
        .collect();
    kept_in_one_folder(&browser, &here);
}

#[gpui::test]
fn a_middle_click_on_a_folder_showing_its_member_closes_only_that_member(cx: &mut TestAppContext) {
    let (browser, members, _) = resting_folder(cx);
    browser.activate_tab(cx, &members[1]);
    browser.redraw(cx);
    middle_click(&browser, cx, leak(format!("tile:{}", members[1].as_str())));
    assert!(!loaded(&browser, &members[1]));
    assert!(
        loaded(&browser, &members[0]) && loaded(&browser, &members[2]),
        "the folder's face is the member in front, so only it closes"
    );
    kept_in_one_folder(&browser, &members);
}

fn folder_held_by_an_earlier_window(cx: &mut TestAppContext) -> (Browser, Vec<String>) {
    cx.update(crate::bind_global_keybindings);
    let host = crate::mock::MockUiHost::fresh();
    let holder = host
        .open_window(WindowKind::Main, Some("https://example.com/"))
        .expect("the first window");
    let store = host.store();
    let tabs: Vec<TabId> = [
        "https://a.example/",
        "https://b.example/",
        "https://c.example/",
    ]
    .iter()
    .map(|url| {
        store
            .dispatch(Action::NewTab {
                window: holder.clone(),
                tab: ardia_state::NewTab {
                    url: Some((*url).to_owned()),
                    ..ardia_state::NewTab::default()
                },
            })
            .expect("a tab")
            .tab
            .expect("its id")
    })
    .collect();
    for tab in &tabs {
        store
            .dispatch(Action::SetPin {
                tab: tab.clone(),
                pin: Some(TabPin::TILE),
            })
            .expect("pinned");
    }
    store
        .dispatch(Action::AddToTileFolder {
            tabs: tabs[1..].to_vec(),
            onto: tabs[0].clone(),
            before: None,
        })
        .expect("foldered");
    let keys: Vec<String> = tabs
        .iter()
        .map(|t| {
            store
                .snapshot()
                .tab(t.as_str())
                .expect("tab")
                .pin_key()
                .to_owned()
        })
        .collect();
    let here = host
        .open_window(WindowKind::Main, Some("https://example.com/here"))
        .expect("a second window");
    (Browser::show(cx, host, here), keys)
}

fn never_activated_copies(cx: &mut TestAppContext) -> (Browser, Vec<String>) {
    let (browser, keys) = folder_held_by_an_earlier_window(cx);
    browser.redraw(cx);
    let state = browser.state();
    for key in &keys {
        let copy = copy_in(&browser, &browser.window, key);
        assert!(
            matches!(
                state.tab(copy.as_str()).map(|t| &t.page.kind),
                Some(ardia_state::model::PageKind::Asleep)
            ),
            "{key}'s copy here was never activated"
        );
        assert!(
            !ardia_state::pin_share::is_page_unloaded(&state, &copy),
            "{key}'s copy shows the page the earlier window holds"
        );
        assert_eq!(live_pages(&browser, key), 1);
    }
    (browser, keys)
}

fn here(browser: &Browser, keys: &[String]) -> Vec<TabId> {
    keys.iter()
        .map(|key| copy_in(browser, &browser.window, key))
        .collect()
}

#[gpui::test]
fn a_middle_click_on_a_folder_of_never_activated_copies_closes_the_pages_another_window_holds(
    cx: &mut TestAppContext,
) {
    let (browser, keys) = never_activated_copies(cx);
    middle_click(&browser, cx, "folder-tile");
    for key in &keys {
        assert_eq!(live_pages(&browser, key), 0, "{key}'s held page closes");
    }
    kept_in_one_folder(&browser, &here(&browser, &keys));
}

#[gpui::test]
fn a_middle_click_on_a_never_activated_copy_in_the_open_folder_closes_the_page_another_window_holds(
    cx: &mut TestAppContext,
) {
    let (browser, keys) = never_activated_copies(cx);
    let copies = here(&browser, &keys);
    click(&browser, cx, "folder-tile");
    middle_click(&browser, cx, member_row(&copies[1]));
    assert_eq!(live_pages(&browser, &keys[1]), 0);
    assert_eq!(live_pages(&browser, &keys[0]), 1);
    assert_eq!(live_pages(&browser, &keys[2]), 1);
    kept_in_one_folder(&browser, &here(&browser, &keys));
}

#[gpui::test]
fn the_folder_menu_unloads_never_activated_copies_and_the_pages_another_window_holds(
    cx: &mut TestAppContext,
) {
    let (browser, keys) = never_activated_copies(cx);
    folder_menu(&browser, cx, "folder-tile");
    let sharing = sharing_on("tile-folder-unload");
    let _ = sharing.taken();
    browser.click(cx, UNLOAD_ALL);
    assert_eq!(
        sharing.take_one("top_apps_unloaded_from_menu"),
        3,
        "counted once per app, not once per window holding it"
    );
    for key in &keys {
        assert_eq!(live_pages(&browser, key), 0, "{key}'s held page closes");
    }
    kept_in_one_folder(&browser, &here(&browser, &keys));
}
