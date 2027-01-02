use std::sync::Arc;

use gpui::TestAppContext;
use state::model::{PageKind, TabPin};
use state::windows::WindowKind;
use state::{Action, ProfileId, TabId};

use super::support::{Browser, window_of};
use crate::UiHost;
use crate::popovers::context_menu::{MenuEntry, MenuItem, find};
use crate::popovers::menu_items::sidebar_menu;
use crate::profiles::menu::profile_item_menu;

fn load(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser.update_page(
        cx,
        tab,
        state::PageUpdate {
            engine_tab_id: Some(Some(format!("engine-{tab}"))),
            ..Default::default()
        },
    );
}

fn loaded_tab(browser: &Browser, cx: &mut TestAppContext, url: &str) -> TabId {
    let tab = browser.new_tab(cx, url);
    load(browser, cx, &tab);
    tab
}

fn add_profile(browser: &Browser, cx: &mut TestAppContext, name: &str) -> ProfileId {
    browser.create_profile(cx, name, None);
    browser
        .state()
        .profile_order
        .last()
        .cloned()
        .expect("the new profile")
}

fn sleep_all(browser: &Browser, profile: &ProfileId) -> MenuItem {
    let state = browser.state();
    sleep_item(&profile_item_menu(
        &state,
        &window_of(browser, &state),
        profile,
        None,
    ))
}

fn sleep_item(menu: &[MenuEntry]) -> MenuItem {
    match find(menu, &["Sleep All Tabs"]) {
        Some(MenuEntry::Item(item)) => item.clone(),
        other => panic!("no Sleep All Tabs item: {other:?}"),
    }
}

fn pick(browser: &Browser, cx: &mut TestAppContext, profile: &ProfileId) {
    run(browser, cx, sleep_all(browser, profile));
}

fn pick_in_sidebar(browser: &Browser, cx: &mut TestAppContext) {
    let state = browser.state();
    let menu = sidebar_menu(&state, &window_of(browser, &state));
    run(browser, cx, sleep_item(&menu));
}

fn run(browser: &Browser, cx: &mut TestAppContext, item: MenuItem) {
    assert!(item.enabled);
    let host: Arc<dyn UiHost> = browser.host.clone();
    cx.update(|cx| {
        for msg in item.msgs {
            msg.deliver(host.as_ref(), Some(&browser.window), cx);
        }
    });
    cx.run_until_parked();
}

fn asleep(browser: &Browser, tab: &TabId) -> bool {
    browser
        .state()
        .tab(tab.as_str())
        .is_some_and(|tab| tab.page.kind == PageKind::Asleep)
}

#[gpui::test]
fn sleeping_the_profile_in_front_moves_to_the_first_other_profile(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.profile();
    let work = add_profile(&browser, cx, "Work");
    add_profile(&browser, cx, "Side");
    let kept = loaded_tab(&browser, cx, "https://example.com/kept");

    browser.switch_profile(cx, &work);
    let row = loaded_tab(&browser, cx, "https://example.com/row");
    browser.set_pin(cx, &row, Some(TabPin::Row));
    let behind = loaded_tab(&browser, cx, "https://example.com/behind");
    let front = loaded_tab(&browser, cx, "https://example.com/front");
    browser.activate_tab(cx, &front);

    pick(&browser, cx, &work);

    assert_eq!(browser.profile(), first);
    for tab in [&row, &behind, &front] {
        assert!(asleep(&browser, tab), "{tab} sleeps");
    }
    assert!(!asleep(&browser, &kept));
    assert!(
        !sleep_all(&browser, &work).enabled,
        "nothing is left to sleep"
    );
}

#[gpui::test]
fn sleeping_the_first_profile_moves_to_the_second(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.profile();
    let work = add_profile(&browser, cx, "Work");
    let front = loaded_tab(&browser, cx, "https://example.com/front");
    browser.activate_tab(cx, &front);

    pick(&browser, cx, &first);

    assert_eq!(browser.profile(), work);
    assert!(asleep(&browser, &front));
}

#[gpui::test]
fn sleeping_another_profile_keeps_the_window_where_it_is(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.profile();
    let work = add_profile(&browser, cx, "Work");
    browser.switch_profile(cx, &work);
    let tab = loaded_tab(&browser, cx, "https://example.com/work");
    browser.switch_profile(cx, &first);

    pick(&browser, cx, &work);

    assert_eq!(browser.profile(), first);
    assert!(asleep(&browser, &tab));
}

#[gpui::test]
fn a_tab_showing_in_another_window_stays_awake(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let work = add_profile(&browser, cx, "Work");
    browser.switch_profile(cx, &work);
    let here = loaded_tab(&browser, cx, "https://example.com/here");
    let before = browser.state();
    browser.act(
        cx,
        Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(work.clone()),
            url: Some("https://example.com/there".into()),
            frame: None,
        },
    );
    let state = browser.state();
    let there = state
        .windows
        .values()
        .find(|window| !before.windows.contains_key(&window.id))
        .and_then(|window| window.active_tab().cloned())
        .expect("the second window shows a tab");
    load(&browser, cx, &there);

    pick(&browser, cx, &work);

    assert!(asleep(&browser, &here));
    assert!(!asleep(&browser, &there));
}

fn only_profile(browser: &Browser, cx: &mut TestAppContext) -> ProfileId {
    let only = browser.profile();
    for profile in browser.state().profile_order.iter() {
        if *profile != only {
            let profile = profile.clone();
            browser.act(cx, Action::DeleteProfile { profile });
        }
    }
    assert_eq!(browser.state().profiles.len(), 1);
    only
}

#[gpui::test]
fn sleeping_the_only_profile_leaves_an_empty_tab_in_front(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let only = only_profile(&browser, cx);
    let behind = loaded_tab(&browser, cx, "https://example.com/behind");
    let front = loaded_tab(&browser, cx, "https://example.com/front");
    browser.activate_tab(cx, &front);

    pick_in_sidebar(&browser, cx);

    assert_eq!(browser.profile(), only);
    for tab in [&behind, &front] {
        assert!(asleep(&browser, tab), "{tab} sleeps");
    }
    let state = browser.state();
    let shown = state.tab(browser.active().as_str()).expect("a tab");
    assert!(shown.url.is_empty());
}

#[gpui::test]
fn sleeping_the_only_profile_from_an_empty_tab_opens_no_second_one(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    only_profile(&browser, cx);
    let behind = loaded_tab(&browser, cx, "https://example.com/behind");
    browser.act(
        cx,
        Action::NewTab {
            window: browser.window.clone(),
            tab: state::NewTab::default(),
        },
    );
    let (empty, tabs) = (browser.active(), browser.state().tabs.len());

    pick_in_sidebar(&browser, cx);

    assert!(asleep(&browser, &behind));
    assert_eq!(browser.active(), empty);
    assert_eq!(browser.state().tabs.len(), tabs);
}

#[gpui::test]
fn the_sidebar_menu_sleeps_the_profile_in_front(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.profile();
    let work = add_profile(&browser, cx, "Work");
    browser.switch_profile(cx, &work);
    let front = loaded_tab(&browser, cx, "https://example.com/front");
    browser.activate_tab(cx, &front);

    pick_in_sidebar(&browser, cx);

    assert_eq!(browser.profile(), first);
    assert!(asleep(&browser, &front));
}

#[gpui::test]
fn sleeping_a_private_window_keeps_it_private_on_an_empty_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    add_profile(&browser, cx, "Work");
    let before = browser.state();
    browser.act(
        cx,
        Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: Some("https://example.com/private".into()),
            frame: None,
        },
    );
    let state = browser.state();
    let private = state
        .windows
        .values()
        .find(|window| !before.windows.contains_key(&window.id))
        .cloned()
        .expect("a private window");
    let tab = private.active_tab().cloned().expect("a private tab");
    load(&browser, cx, &tab);

    let state = browser.state();
    let window = state.window(private.id.as_str()).expect("still open");
    run(&browser, cx, sleep_item(&sidebar_menu(&state, window)));

    assert!(asleep(&browser, &tab));
    let state = browser.state();
    let window = state.window(private.id.as_str()).expect("still open");
    assert_eq!(window.profile_id, private.profile_id);
    let shown = state.active_tab(private.id.as_str()).expect("a tab");
    assert!(shown.url.is_empty());
}
