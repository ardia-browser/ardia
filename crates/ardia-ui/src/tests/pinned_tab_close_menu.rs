use ardia_state::TabId;
use ardia_state::actions::Action;
use ardia_state::model::TabPin;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::support::Browser;
use crate::msg::MenuTarget;
use crate::popovers::context_menu::{MenuEntry, find};
use crate::popovers::menu_items::tab_or_selection;

const CLOSE: &str = "menu-close";

fn row_of(tab: &TabId) -> &'static str {
    Box::leak(format!("tab-row:{}", tab.as_str()).into_boxed_str())
}

fn with_pinned_tab(cx: &mut TestAppContext) -> (Browser, TabId, TabId) {
    let browser = Browser::open(cx);
    let regular = browser.active();
    let pinned = browser.new_tab(cx, "https://docs.example/");
    browser.act(
        cx,
        Action::SetPin {
            tab: pinned.clone(),
            pin: Some(TabPin::Row),
        },
    );
    browser.act(
        cx,
        Action::ActivateTab {
            tab: pinned.clone(),
        },
    );
    browser.redraw(cx);
    (browser, pinned, regular)
}

fn right_click(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser.settle_rows(cx);
    let at = browser
        .bounds(cx, row_of(tab))
        .expect("the pinned tab is on screen")
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "context-menu").is_some(),
        "right-clicking the pinned tab opens its menu"
    );
    let target = browser.view(cx, |view| {
        view.ui().menu.as_ref().map(|(target, _)| target.clone())
    });
    assert_eq!(
        target,
        Some(MenuTarget::Tab(tab.clone())),
        "the menu belongs to the pinned tab"
    );
}

fn loaded(browser: &Browser, tab: &TabId) -> bool {
    browser
        .state()
        .tab(tab.as_str())
        .is_some_and(|t| t.page.has_page())
}

fn still_pinned(browser: &Browser, tab: &TabId) -> bool {
    browser
        .state()
        .tab(tab.as_str())
        .is_some_and(|t| t.pin == Some(TabPin::Row))
}

fn menu_of(browser: &Browser, tab: &TabId) -> Vec<MenuEntry> {
    let state = browser.state();
    let window = state
        .window(browser.window.as_str())
        .map(|w| w.as_ref().clone())
        .expect("window");
    tab_or_selection(&state, &window, tab)
}

#[gpui::test]
fn an_open_pinned_tab_closes_from_its_menu_and_stays_pinned(cx: &mut TestAppContext) {
    let (browser, pinned, _) = with_pinned_tab(cx);
    assert!(loaded(&browser, &pinned));
    right_click(&browser, cx, &pinned);
    browser.click(cx, CLOSE);
    assert!(browser.bounds(cx, "context-menu").is_none());
    assert!(
        !loaded(&browser, &pinned),
        "Close Tab drops the pinned tab's page"
    );
    assert!(still_pinned(&browser, &pinned), "Close Tab keeps it pinned");
    right_click(&browser, cx, &pinned);
    assert!(
        browser.bounds(cx, CLOSE).is_none(),
        "a pinned tab with no page offers no Close Tab"
    );
}

#[gpui::test]
fn close_tab_from_the_menu_and_from_the_key_leave_a_pinned_tab_the_same(cx: &mut TestAppContext) {
    let (by_key, key_tab, _) = with_pinned_tab(cx);
    by_key
        .handle
        .update(cx, |view, window, cx| {
            view.run_command("closeTab", window, cx)
        })
        .expect("run");
    cx.run_until_parked();
    let (by_menu, menu_tab, _) = with_pinned_tab(cx);
    right_click(&by_menu, cx, &menu_tab);
    by_menu.click(cx, CLOSE);
    let key = by_key.state();
    let menu = by_menu.state();
    let key_kept = key.tab(key_tab.as_str()).expect("kept");
    let menu_kept = menu.tab(menu_tab.as_str()).expect("kept");
    assert_eq!(key_kept.pin, menu_kept.pin);
    assert_eq!(key_kept.page.has_page(), menu_kept.page.has_page());
    assert_eq!(key_kept.url, menu_kept.url);
}

#[gpui::test]
fn close_tab_on_the_shown_pinned_tab_shows_the_close_tab_shortcut(cx: &mut TestAppContext) {
    let (browser, pinned, _) = with_pinned_tab(cx);
    let close_tab = crate::keybindings::hint(&browser.state(), "closeTab");
    assert!(close_tab.is_some());
    match find(&menu_of(&browser, &pinned), &["Close Tab"]) {
        Some(MenuEntry::Item(item)) => assert_eq!(item.shortcut, close_tab),
        other => panic!("no Close Tab item: {other:?}"),
    }
}

#[gpui::test]
fn a_top_app_keeps_unload_and_gets_no_second_close_item(cx: &mut TestAppContext) {
    let (browser, tile, _) = with_pinned_tab(cx);
    browser.act(
        cx,
        Action::SetPin {
            tab: tile.clone(),
            pin: Some(TabPin::Tile { folder: None }),
        },
    );
    browser.redraw(cx);
    let menu = menu_of(&browser, &tile);
    assert!(find(&menu, &["Unload"]).is_some());
    assert!(find(&menu, &["Close Tab"]).is_none());
}
