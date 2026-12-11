use std::sync::Arc;

use ardia_engine::{
    ExtensionMenuButton, ExtensionMenuClick, ExtensionMenuItem, ExtensionMenuItemKind,
    ExtensionMenuModifier,
};
use ardia_state::TabId;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

use super::support::{Browser, CLICK_REACH, window_of};
use crate::host::TabMenuExtensions;
use crate::mock::HostCall;
use crate::msg::{MenuTarget, Msg};
use crate::popovers::context_menu::{MenuEntry, find, titles};
use crate::popovers::menu_items::tab_or_selection_full;
use crate::popovers::tab_menu_extras::{
    TabExtras, answers_every_button, clicked_with, extension_entries, extension_modifiers,
};

const DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn item(id: &str, title: &str) -> ExtensionMenuItem {
    ExtensionMenuItem {
        extension: "groups".into(),
        id: id.into(),
        title: title.into(),
        ..ExtensionMenuItem::default()
    }
}

fn separator(id: &str) -> ExtensionMenuItem {
    ExtensionMenuItem {
        kind: ExtensionMenuItemKind::Separator,
        ..item(id, "")
    }
}

fn simple_tab_groups() -> Vec<ExtensionMenuItem> {
    vec![
        ExtensionMenuItem {
            icon: Some(DOT.into()),
            children: vec![
                separator("lead"),
                ExtensionMenuItem {
                    kind: ExtensionMenuItemKind::Radio,
                    checked: true,
                    icon: Some(DOT.into()),
                    ..item("work", "Work")
                },
                separator("one"),
                separator("two"),
                ExtensionMenuItem {
                    kind: ExtensionMenuItemKind::Checkbox,
                    checked: true,
                    ..item("pinned", "Keep Pinned")
                },
                ExtensionMenuItem {
                    enabled: false,
                    ..item("archived", "Archived")
                },
                ExtensionMenuItem {
                    checked: true,
                    ..item("plain", "Plain")
                },
                separator("trail"),
            ],
            ..item("move", "Move tab to group")
        },
        item("create", "Create new group"),
    ]
}

fn extras(items: Option<Vec<ExtensionMenuItem>>) -> TabExtras {
    TabExtras {
        extensions: items.map(Arc::new),
        ..TabExtras::default()
    }
}

fn menu(browser: &Browser, tab: &TabId, extras: &TabExtras) -> Vec<MenuEntry> {
    let state = browser.state();
    tab_or_selection_full(&state, &window_of(browser, &state), tab, &[], extras)
}

fn click_of(entry: Option<&MenuEntry>) -> ExtensionMenuClick {
    match entry {
        Some(MenuEntry::Item(item)) => item
            .msgs
            .iter()
            .find_map(|msg| match msg {
                Msg::ExtensionMenuClick { click, .. } => Some(click.clone()),
                _ => None,
            })
            .expect("a click"),
        other => panic!("not an item: {other:?}"),
    }
}

#[gpui::test]
fn extension_items_come_last_after_a_separator(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    let plain = titles(&menu(&browser, &tab, &extras(None)));
    assert_ne!(plain.last().map(String::as_str), Some("-"));
    assert_eq!(
        titles(&menu(&browser, &tab, &extras(Some(Vec::new())))),
        plain
    );
    let with = titles(&menu(&browser, &tab, &extras(Some(simple_tab_groups()))));
    assert_eq!(with[..plain.len()], plain[..]);
    assert_eq!(
        with[plain.len()..],
        ["-", "Move tab to group", "Create new group"]
    );
}

#[gpui::test]
fn a_selection_menu_ends_with_the_right_clicked_tabs_extension_items(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second.test/");
    browser.act(
        cx,
        ardia_state::Action::SelectTabs {
            window: browser.window.clone(),
            tabs: vec![first, second.clone()],
        },
    );
    let entries = menu(&browser, &second, &extras(Some(simple_tab_groups())));
    assert!(titles(&entries).contains(&"Close 2 Tabs".to_owned()));
    let click = match entries.last() {
        Some(MenuEntry::Item(item)) => item.msgs.iter().find_map(|msg| match msg {
            Msg::ExtensionMenuClick { tab, .. } => Some(tab.clone()),
            _ => None,
        }),
        other => panic!("last: {other:?}"),
    };
    assert_eq!(click, Some(second));
}

#[gpui::test]
fn extension_items_keep_their_submenus_icons_marks_and_state(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    let entries = extension_entries(&tab, &simple_tab_groups());
    let Some(MenuEntry::Submenu(parent)) = find(&entries, &["Move tab to group"]) else {
        panic!("a submenu: {entries:?}");
    };
    assert_eq!(parent.image.as_deref(), Some(DOT));
    assert!(parent.verbatim && parent.enabled);
    assert_eq!(
        titles(&parent.children),
        ["Work", "-", "Keep Pinned", "Archived", "Plain"],
        "leading, doubled and trailing separators fold away"
    );
    let row = |path: &[&str]| match find(&entries, path) {
        Some(MenuEntry::Item(item)) => item.clone(),
        other => panic!("{path:?}: {other:?}"),
    };
    let work = row(&["Move tab to group", "Work"]);
    assert!(work.checked && work.radio && work.enabled);
    assert_eq!(work.image.as_deref(), Some(DOT));
    assert!(crate::primitives::favicon::cached_data_uri(DOT).is_some());
    let pinned = row(&["Move tab to group", "Keep Pinned"]);
    assert!(pinned.checked && !pinned.radio);
    let archived = row(&["Move tab to group", "Archived"]);
    assert!(!archived.enabled);
    let plain = row(&["Move tab to group", "Plain"]);
    assert!(!plain.checked, "only checkbox and radio items show a mark");
    assert_eq!(
        click_of(find(&entries, &["Move tab to group", "Work"])),
        ExtensionMenuClick {
            extension: "groups".into(),
            id: "work".into(),
            button: ExtensionMenuButton::Left,
            modifiers: Vec::new(),
        }
    );
}

#[test]
fn held_keys_become_firefox_modifier_names() {
    let held = Modifiers {
        control: true,
        alt: true,
        shift: true,
        platform: true,
        function: false,
    };
    assert_eq!(
        extension_modifiers(&held, false),
        [
            ExtensionMenuModifier::Shift,
            ExtensionMenuModifier::Alt,
            ExtensionMenuModifier::Ctrl
        ]
    );
    assert_eq!(
        extension_modifiers(&held, true),
        [
            ExtensionMenuModifier::Shift,
            ExtensionMenuModifier::Alt,
            ExtensionMenuModifier::MacCtrl,
            ExtensionMenuModifier::Command
        ]
    );
    let msgs = vec![
        Msg::Count("unrelated"),
        Msg::ExtensionMenuClick {
            tab: TabId::new("t"),
            click: ExtensionMenuClick::default(),
        },
    ];
    assert!(answers_every_button(&msgs));
    assert!(!answers_every_button(&msgs[..1]));
    let clicked = clicked_with(&msgs, ExtensionMenuButton::Middle, &Modifiers::shift());
    assert_eq!(clicked[0], msgs[0]);
    assert_eq!(
        clicked[1],
        Msg::ExtensionMenuClick {
            tab: TabId::new("t"),
            click: ExtensionMenuClick {
                button: ExtensionMenuButton::Middle,
                modifiers: vec![ExtensionMenuModifier::Shift],
                ..ExtensionMenuClick::default()
            },
        }
    );
}

fn open_menu(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(
                Msg::Menu(Some((
                    MenuTarget::Tab(tab.clone()),
                    point(px(60.), px(40.)),
                ))),
                window,
                cx,
            )
        })
        .expect("open");
    browser.redraw(cx);
}

fn press(
    browser: &Browser,
    cx: &mut TestAppContext,
    selector: &'static str,
    button: MouseButton,
    modifiers: Modifiers,
) {
    cx.executor().advance_clock(CLICK_REACH);
    browser.redraw(cx);
    let at = browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"))
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, button, modifiers);
    visual.simulate_mouse_up(at, button, modifiers);
    visual.run_until_parked();
}

fn hover_into_submenu(
    browser: &Browser,
    cx: &mut TestAppContext,
    parent: &'static str,
    row: &'static str,
) {
    browser.redraw(cx);
    let from = browser
        .bounds(cx, parent)
        .unwrap_or_else(|| panic!("{parent} is on screen"))
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(from, None, Modifiers::none());
    visual.run_until_parked();
    cx.executor().advance_clock(CLICK_REACH);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "context-submenu").is_some(),
        "hovering {parent} opens its submenu"
    );
    let to = browser
        .bounds(cx, row)
        .unwrap_or_else(|| panic!("{row} is on screen"))
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        visual.simulate_mouse_move(
            point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
            None,
            Modifiers::none(),
        );
        visual.run_until_parked();
    }
    cx.executor().advance_clock(CLICK_REACH);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "context-submenu").is_some(),
        "the submenu stays open under the pointer"
    );
}

fn clicks(browser: &Browser) -> Vec<(TabId, ExtensionMenuClick)> {
    browser
        .host
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::TabMenuExtensionClick(tab, click) => Some((tab, click)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn each_mouse_button_on_an_extension_row_runs_it_and_closes_the_menu(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser.host.set_tab_menu_extensions(
        &tab,
        TabMenuExtensions::Items(Arc::new(simple_tab_groups())),
    );
    let held = extension_modifiers(&Modifiers::control(), cfg!(target_os = "macos"));
    for (button, modifiers, sent, sent_modifiers) in [
        (
            MouseButton::Left,
            Modifiers::control(),
            ExtensionMenuButton::Left,
            held,
        ),
        (
            MouseButton::Middle,
            Modifiers::none(),
            ExtensionMenuButton::Middle,
            Vec::new(),
        ),
        (
            MouseButton::Right,
            Modifiers::none(),
            ExtensionMenuButton::Right,
            Vec::new(),
        ),
    ] {
        browser.host.take_calls();
        open_menu(&browser, cx, &tab);
        assert!(browser.bounds(cx, "context-menu").is_some());
        press(&browser, cx, "menu-ext:groups:create", button, modifiers);
        assert_eq!(
            clicks(&browser),
            [(
                tab.clone(),
                ExtensionMenuClick {
                    extension: "groups".into(),
                    id: "create".into(),
                    button: sent,
                    modifiers: sent_modifiers,
                }
            )],
            "{button:?}"
        );
        assert!(
            browser.bounds(cx, "context-menu").is_none(),
            "{button:?} closes the menu"
        );
    }
    assert_eq!(browser.host.tab_menu_extension_asks(), vec![tab; 3]);
}

#[gpui::test]
fn each_mouse_button_on_a_submenu_extension_row_runs_it_and_closes_the_menu(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser.host.set_tab_menu_extensions(
        &tab,
        TabMenuExtensions::Items(Arc::new(simple_tab_groups())),
    );
    for (button, sent) in [
        (MouseButton::Right, ExtensionMenuButton::Right),
        (MouseButton::Middle, ExtensionMenuButton::Middle),
        (MouseButton::Left, ExtensionMenuButton::Left),
    ] {
        browser.host.take_calls();
        open_menu(&browser, cx, &tab);
        hover_into_submenu(&browser, cx, "menu-ext:groups:move", "menu-ext:groups:work");
        press(
            &browser,
            cx,
            "menu-ext:groups:work",
            button,
            Modifiers::none(),
        );
        assert_eq!(
            clicks(&browser),
            [(
                tab.clone(),
                ExtensionMenuClick {
                    extension: "groups".into(),
                    id: "work".into(),
                    button: sent,
                    modifiers: Vec::new(),
                }
            )],
            "{button:?}"
        );
        assert!(
            browser.bounds(cx, "context-menu").is_none(),
            "{button:?} closes the menu"
        );
    }
}

#[gpui::test]
fn the_middle_button_leaves_a_regular_row_alone(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    let before = browser.tab_count();
    open_menu(&browser, cx, &tab);
    press(
        &browser,
        cx,
        "menu-duplicate",
        MouseButton::Middle,
        Modifiers::none(),
    );
    assert_eq!(browser.tab_count(), before);
    assert!(browser.bounds(cx, "context-menu").is_some());
}

#[gpui::test]
fn the_menu_waits_for_its_extension_items_and_shows_once_they_answer(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser
        .host
        .set_tab_menu_extensions(&tab, TabMenuExtensions::Waiting);
    open_menu(&browser, cx, &tab);
    assert!(browser.bounds(cx, "context-menu").is_none());
    browser.host.set_tab_menu_extensions(
        &tab,
        TabMenuExtensions::Items(Arc::new(simple_tab_groups())),
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "context-menu").is_some());
    assert!(browser.bounds(cx, "menu-ext:groups:create").is_some());
}

#[gpui::test]
fn the_host_wakes_a_waiting_menu_without_a_frame_of_its_own(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    browser
        .host
        .set_tab_menu_extensions(&tab, TabMenuExtensions::Waiting);
    open_menu(&browser, cx, &tab);
    assert!(browser.bounds(cx, "context-menu").is_none());
    browser.host.set_tab_menu_extensions(
        &tab,
        TabMenuExtensions::Items(Arc::new(simple_tab_groups())),
    );
    assert!(
        browser.bounds(cx, "context-menu").is_none(),
        "a waiting menu draws no frames of its own"
    );
    browser
        .host
        .signal()
        .emit(crate::host_data::HostTopics::TAB_MENU);
    assert!(browser.bounds(cx, "context-menu").is_some());
    assert!(browser.bounds(cx, "menu-ext:groups:create").is_some());
}

#[gpui::test]
fn without_items_the_menu_shows_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    open_menu(&browser, cx, &tab);
    assert!(browser.bounds(cx, "context-menu").is_some());
    assert!(browser.bounds(cx, "menu-ext:groups:create").is_none());
}
