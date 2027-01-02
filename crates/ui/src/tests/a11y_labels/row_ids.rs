use super::*;
use crate::host_data::HostTopics;
use crate::mock::HostCall;
use crate::msg::Msg;
use crate::settings::data::SettingsQuery;
use crate::settings::subpages::{OPEN_PASSWORDS, Sheet};
use crate::site::model::{DeviceAsk, DeviceOptionView, PasswordAsk};
use crate::site::{SiteAnswer, SitePage};
use crate::sync_api::{DeviceKind, RemoteTab, RemoteTabs};
use crate::tests::support::{SteppedClock, default_profile, open_settings, send_settings_command};
use crate::window::page_overlays::{HistoryDirection, NavigationStep, PaneOverlayMsg};
use serde_json::json;
use std::collections::HashSet;

fn named(tree: &[Spoken], name: &str) -> NodeId {
    tree.iter()
        .find(|node| node.presses && node.label.contains(name))
        .unwrap_or_else(|| panic!("{name} can be pressed"))
        .node
}

fn all_named(tree: &[Spoken], name: &str) -> Vec<NodeId> {
    tree.iter()
        .filter(|node| node.presses && node.label.contains(name))
        .map(|node| node.node)
        .collect()
}

fn gone(tree: &[Spoken], node: NodeId) -> bool {
    tree.iter().all(|shown| shown.node != node)
}

fn save_passwords(host: &MockUiHost, saved: &[(&str, &str)]) {
    let rows: Vec<_> = saved
        .iter()
        .map(|(site, username)| json!({"origin": format!("https://{site}.example"), "username": username}))
        .collect();
    host.set_settings_value(
        SettingsQuery::Passwords(default_profile(host)),
        json!({ "passwords": rows }),
    );
    host.signal().emit(HostTopics::SYNC);
}

fn password_settings(
    cx: &mut TestAppContext,
    saved: &[(&str, &str)],
) -> (Arc<MockUiHost>, gpui::WindowHandle<SettingsWindowView>) {
    let (host, handle) = open_settings(cx);
    host.set_settings_value(
        SettingsQuery::PasswordsUnlocked(default_profile(&host)),
        json!(true),
    );
    save_passwords(&host, saved);
    send_settings_command(cx, handle, OPEN_PASSWORDS);
    (host, handle)
}

fn open_password(
    cx: &mut TestAppContext,
    handle: gpui::WindowHandle<SettingsWindowView>,
) -> Option<(String, String)> {
    handle.read_view(cx, |view, _| match &view.sub.sheet {
        Some(Sheet::Password { saved, .. }) => Some((saved.origin.clone(), saved.username.clone())),
        _ => None,
    })
}

#[gpui::test]
fn a_stale_press_on_a_deleted_password_never_opens_the_one_that_moved_up(cx: &mut TestAppContext) {
    let (host, handle) = password_settings(cx, &[("alpha", "ada"), ("bravo", "bea")]);
    let before = spoken(cx, handle.into());
    let (alpha, bravo) = (named(&before, "alpha"), named(&before, "bravo"));

    save_passwords(&host, &[("bravo", "bea")]);
    let after = spoken(cx, handle.into());
    assert!(gone(&after, alpha));
    assert_eq!(named(&after, "bravo"), bravo);
    press(cx, handle.into(), alpha);
    assert_eq!(open_password(cx, handle), None);

    save_passwords(
        &host,
        &[("aaron", "abe"), ("alpha", "ada"), ("bravo", "bea")],
    );
    let after = spoken(cx, handle.into());
    assert_eq!(named(&after, "alpha"), alpha);
    assert_eq!(named(&after, "bravo"), bravo);
    press(cx, handle.into(), bravo);
    assert_eq!(
        open_password(cx, handle),
        Some(("https://bravo.example".into(), "bea".into()))
    );
}

#[gpui::test]
fn passwords_for_one_site_each_have_their_own_id(cx: &mut TestAppContext) {
    let saved = [("alpha", "ada"), ("alpha", ""), ("alpha", "bea")];
    let (host, handle) = password_settings(cx, &saved);
    let rows = all_named(&spoken(cx, handle.into()), "alpha");
    assert_eq!(rows.iter().collect::<HashSet<_>>().len(), 3);

    save_passwords(&host, &[saved[2], saved[0], saved[1]]);
    let moved = all_named(&spoken(cx, handle.into()), "alpha");
    assert_eq!(moved, [rows[2], rows[0], rows[1]]);
    press(cx, handle.into(), rows[2]);
    assert_eq!(
        open_password(cx, handle),
        Some(("https://alpha.example".into(), "bea".into()))
    );

    send_settings_command(cx, handle, "settings:sub:sheetClose");
    save_passwords(&host, &[saved[0], saved[0]]);
    let twice = all_named(&spoken(cx, handle.into()), "alpha");
    assert_eq!(twice.iter().collect::<HashSet<_>>().len(), 2);
}

fn ask_for_device(browser: &Browser, tab: &TabId, names: &[&str]) {
    browser.host.set_site_page(
        tab.clone(),
        Some(SitePage {
            device: Some(DeviceAsk {
                id: 4,
                title: "news.example wants to pair".into(),
                options: names
                    .iter()
                    .map(|name| DeviceOptionView {
                        name: (*name).into(),
                        ..DeviceOptionView::default()
                    })
                    .collect(),
                ..DeviceAsk::default()
            }),
            ..SitePage::default()
        }),
    );
}

fn chosen_devices(browser: &Browser) -> Vec<i32> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::SiteAnswer(_, SiteAnswer::ChooseDevice { index, .. }) => Some(index),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_device_choice_follows_the_device_when_the_list_changes(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://news.example/story");
    let window: AnyWindowHandle = browser.handle.into();
    let connect = |cx: &mut TestAppContext| {
        let node = find(&spoken(cx, window), Role::Button, "Connect").node;
        press(cx, window, node);
    };
    ask_for_device(&browser, &tab, &["Keyboard", "Mouse", "Pen"]);
    let before = spoken(cx, window);
    let [keyboard, mouse] = ["Keyboard", "Mouse"].map(|name| named(&before, name));

    ask_for_device(&browser, &tab, &["Mouse", "Pen"]);
    let after = spoken(cx, window);
    assert!(gone(&after, keyboard));
    assert_eq!(named(&after, "Mouse"), mouse);
    press(cx, window, keyboard);
    connect(cx);
    assert!(chosen_devices(&browser).is_empty());

    press(cx, window, mouse);
    ask_for_device(&browser, &tab, &["Keyboard", "Pen", "Mouse"]);
    connect(cx);
    assert_eq!(chosen_devices(&browser), [2]);

    press(cx, window, mouse);
    ask_for_device(&browser, &tab, &["Keyboard", "Pen"]);
    connect(cx);
    assert_eq!(chosen_devices(&browser), [2], "the chosen device left");
}

#[gpui::test]
fn devices_with_one_name_are_never_taken_for_each_other(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://news.example/story");
    let window: AnyWindowHandle = browser.handle.into();
    ask_for_device(&browser, &tab, &["Gamepad", "Gamepad"]);
    let pads = all_named(&spoken(cx, window), "Gamepad");
    assert_eq!(pads.iter().collect::<HashSet<_>>().len(), 2);
    press(cx, window, pads[0]);
    ask_for_device(&browser, &tab, &["Gamepad"]);
    let left = spoken(cx, window);
    assert!(gone(&left, pads[0]) && gone(&left, pads[1]));
    let connect = find(&left, Role::Button, "Connect").node;
    press(cx, window, connect);
    assert!(chosen_devices(&browser).is_empty());

    ask_for_device(&browser, &tab, &["Gamepad", "Gamepad"]);
    let connect = find(&spoken(cx, window), Role::Button, "Connect").node;
    press(cx, window, connect);
    assert!(
        chosen_devices(&browser).is_empty(),
        "a choice that left stays gone when another device takes its name"
    );
}

#[test]
fn a_device_with_an_engine_id_keeps_its_key_when_it_is_renamed() {
    let keys = |options: &[(&str, &str)]| {
        let options = options
            .iter()
            .map(|(id, name)| DeviceOptionView {
                id: (*id).into(),
                name: (*name).into(),
                ..DeviceOptionView::default()
            })
            .collect();
        DeviceAsk {
            options,
            ..DeviceAsk::default()
        }
        .option_keys()
    };
    let before = keys(&[("1", "Gamepad"), ("2", "Gamepad")]);
    let after = keys(&[("2", "Gamepad (2)"), ("", "id:2")]);
    assert_ne!(before[0], before[1]);
    assert_eq!(after[0], before[1]);
    assert_ne!(after[1], before[1]);
}

#[gpui::test]
fn a_username_choice_keeps_its_id_when_the_one_above_leaves(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://login.example/");
    let window: AnyWindowHandle = browser.handle.into();
    let ask = |names: &[&str]| {
        browser.host.set_site_page(
            tab.clone(),
            Some(SitePage {
                password: Some(PasswordAsk {
                    origin: "https://login.example".into(),
                    username: "hopper".into(),
                    usernames: names.iter().map(|name| (*name).to_owned()).collect(),
                    update: true,
                    ..PasswordAsk::default()
                }),
                ..SitePage::default()
            }),
        );
    };
    ask(&["ada", "grace", "hopper"]);
    let before = spoken(cx, window);
    let (ada, grace) = (named(&before, "ada"), named(&before, "grace"));
    ask(&["grace", "hopper"]);
    let after = spoken(cx, window);
    assert!(gone(&after, ada));
    assert_eq!(named(&after, "grace"), grace);
}

#[gpui::test]
fn a_stale_press_on_a_back_menu_page_never_opens_another_page(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    let window: AnyWindowHandle = browser.handle.into();
    let visit = |names: &[&str]| {
        let steps = names
            .iter()
            .enumerate()
            .map(|(at, name)| NavigationStep {
                url: format!("https://{name}.example/"),
                title: format!("Page {name}"),
                current: at + 1 == names.len(),
            })
            .collect();
        browser.host.stage(|staged| {
            staged.navigation.insert(tab.clone(), steps);
        });
    };
    let toggle = |cx: &mut TestAppContext| {
        browser.update(cx, |view, window, cx| {
            view.handle(
                Msg::PaneOverlay(PaneOverlayMsg::ToggleHistory {
                    tab: tab.clone(),
                    direction: HistoryDirection::Back,
                    anchor: None,
                }),
                window,
                cx,
            )
        });
        browser.redraw(cx);
    };
    visit(&["alpha", "bravo", "here"]);
    toggle(cx);
    let bravo = named(&spoken(cx, window), "Page bravo");
    toggle(cx);
    visit(&["alpha", "bravo", "charlie", "here"]);
    toggle(cx);
    let after = spoken(cx, window);
    assert_ne!(named(&after, "Page charlie"), bravo);
    press(cx, window, bravo);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "history-menu").is_some());
}

#[gpui::test]
fn split_pane_suggestions_keep_their_ids_as_the_query_narrows(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    for name in ["alpha", "bravo", "charlie"] {
        titled(
            &browser,
            cx,
            &format!("https://{name}.example/"),
            &format!("Seen {name}"),
        );
    }
    browser.new_tab(cx, "https://elsewhere.example/");
    browser.act(
        cx,
        Action::OpenSplitPane {
            window: browser.window.clone(),
            side: state::splits::SplitSide::Right,
            url: None,
        },
    );
    browser.settle_split_motion(cx);
    let window: AnyWindowHandle = browser.handle.into();
    let listed = |cx: &mut TestAppContext| -> Vec<(String, NodeId)> {
        spoken(cx, window)
            .into_iter()
            .filter(|node| node.role == Role::Button && node.label.starts_with("Seen "))
            .map(|node| (node.label, node.node))
            .collect()
    };
    browser.typed(cx, "seen");
    let before = listed(cx);
    assert_eq!(before.len(), 3);
    let (last, kept) = before.last().expect("a suggestion").clone();
    let query = last.split([' ', ',']).nth(1).expect("a name").to_owned();
    browser.typed(cx, &format!(" {query}"));
    assert_eq!(listed(cx), [(last, kept)]);
}

#[gpui::test]
fn a_stale_press_on_a_player_chip_never_switches_to_another_tab(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    crate::tests::media_sessions::playing_in_background(cx, &browser, 2, |_| None);
    let window: AnyWindowHandle = browser.handle.into();
    let chip = |cx: &mut TestAppContext| {
        browser.settle_split_motion(cx);
        let tree = spoken(cx, window);
        let shown = tree
            .iter()
            .find(|node| node.presses && node.label.starts_with("Switch to "));
        let shown = shown.expect("a chip for the other tab");
        (shown.label.clone(), shown.node)
    };
    let first = chip(cx);
    press(cx, window, first.1);
    let swapped = chip(cx);
    assert_ne!(swapped.0, first.0);
    assert_ne!(swapped.1, first.1);
    press(cx, window, first.1);
    assert_eq!(chip(cx), swapped);
    press(cx, window, swapped.1);
    assert_eq!(chip(cx), first);
}

#[gpui::test]
fn a_settings_menu_choice_keeps_its_id_when_one_above_is_removed(cx: &mut TestAppContext) {
    let (host, handle) = open_settings(cx);
    let engines = |names: &[&str]| {
        let list: Vec<_> = names
            .iter()
            .map(|name| {
                json!({
                    "id": name, "keyword": name, "name": format!("Engine {name}"),
                    "url": format!("https://{name}.example/?q=%s"),
                })
            })
            .collect();
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("customSearchEngines", json!(list)),
            from_sync: false,
        });
    };
    engines(&["alpha", "bravo"]);
    cx.run_until_parked();
    handle
        .update(cx, |view, _, cx| view.reveal("general.searchEngine", cx))
        .expect("open");
    send_settings_command(cx, handle, "settings:fittedMenu:general.searchEngine");
    let before = spoken(cx, handle.into());
    let [alpha, bravo] = ["Engine alpha", "Engine bravo"].map(|name| named(&before, name));
    engines(&["bravo"]);
    let after = spoken(cx, handle.into());
    assert!(gone(&after, alpha));
    assert_eq!(named(&after, "Engine bravo"), bravo);
}

#[gpui::test]
fn a_synced_tab_keeps_its_menu_key_when_a_newer_one_arrives(cx: &mut TestAppContext) {
    use crate::popovers::context_menu::MenuEntry;
    let browser = Browser::open(cx);
    let keys = |names: &[&str]| -> Vec<String> {
        let devices = [RemoteTabs {
            device_id: "D".into(),
            name: "Phone".into(),
            kind: DeviceKind::Phone,
            os: None,
            tabs: names
                .iter()
                .map(|name| RemoteTab {
                    url: format!("https://{name}.example/"),
                    title: (*name).into(),
                })
                .collect(),
        }];
        let profile = crate::tests::support::profile_of(&browser);
        let Some(MenuEntry::Submenu(menu)) =
            crate::sidebar::overflow_menu::synced_devices_entry(&profile, &devices)
        else {
            panic!("a menu of synced tabs");
        };
        menu.children
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item(item) => Some(item.key.to_string()),
                _ => None,
            })
            .skip(1)
            .collect()
    };
    let before = keys(&["alpha", "bravo"]);
    let after = keys(&["charlie", "alpha", "bravo"]);
    assert_eq!(after[1..], before);
    let twice = keys(&["alpha", "alpha"]);
    assert_ne!(twice[0], twice[1]);
}
