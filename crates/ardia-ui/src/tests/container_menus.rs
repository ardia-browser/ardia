use ardia_state::ids::ContainerId;
use ardia_state::profiles::ColorChoice;
use ardia_state::{Action, TabId};
use gpui::TestAppContext;

use super::support::{Browser, send_msg};
use crate::msg::{MenuTarget, Msg};
use crate::popovers::context_menu::{MenuEntry, find, titles};
use crate::popovers::menu_items::{sidebar_menu, tab_or_selection};
use ardia_state::settings::SettingsPatch;

fn enable(browser: &Browser, cx: &mut TestAppContext, on: bool) {
    browser.patch(cx, SettingsPatch::new().set("containersEnabled", on));
}

fn assign(browser: &Browser, cx: &mut TestAppContext, tab: &TabId, id: ContainerId) {
    browser.act(
        cx,
        Action::MoveTabToContainer {
            tab: tab.clone(),
            container: Some(id),
        },
    );
}

fn open_move_menu(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    let at = gpui::point(gpui::px(60.), gpui::px(80.));
    send_msg(
        browser,
        cx,
        Msg::Menu(Some((MenuTarget::Tab(tab.clone()), at))),
    );
    browser.redraw(cx);
    browser.click(cx, "menu-moveToContainer");
    browser.redraw(cx);
}

fn create(browser: &Browser, cx: &mut TestAppContext, tab: &TabId, name: &str) -> ContainerId {
    enable(browser, cx, true);
    let profile = browser.state().tabs[tab].profile_id.clone();
    browser.act(
        cx,
        Action::CreateContainer {
            profile: profile.clone(),
            name: name.to_owned(),
            color: ColorChoice::default(),
            icon: None,
        },
    );
    browser.state().profiles[&profile]
        .containers
        .iter()
        .find(|container| container.name == name)
        .expect("created container")
        .id
        .clone()
}

fn tab_menu(browser: &Browser, tab: &TabId) -> Vec<MenuEntry> {
    let state = browser.state();
    tab_or_selection(&state, &state.windows[&browser.window], tab)
}

fn new_tab_menu(browser: &Browser) -> Vec<MenuEntry> {
    let state = browser.state();
    sidebar_menu(&state, &state.windows[&browser.window])
}

fn children<'a>(entries: &'a [MenuEntry], path: &[&str]) -> &'a [MenuEntry] {
    match find(entries, path) {
        Some(MenuEntry::Submenu(sub)) => &sub.children,
        other => panic!("{path:?} is not a submenu: {other:?}"),
    }
}

fn checked_titles(entries: &[MenuEntry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Item(item) if item.checked => Some(item.title.to_string()),
            _ => None,
        })
        .collect()
}

fn remove_defaults(browser: &Browser, cx: &mut TestAppContext) {
    let state = browser.state();
    let profile = &state.tabs[&browser.active()].profile_id;
    for container in &state.profiles[profile].containers {
        browser.act(
            cx,
            Action::DeleteContainer {
                profile: profile.clone(),
                container: container.id.clone(),
            },
        );
    }
}

#[gpui::test]
fn a_profile_without_containers_has_no_container_menus(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    remove_defaults(&browser, cx);
    enable(&browser, cx, true);
    let tab = browser.active();
    assert!(find(&tab_menu(&browser, &tab), &["Move to Container"]).is_none());
    assert!(find(&new_tab_menu(&browser), &["New Tab in Container"]).is_none());
}

#[gpui::test]
fn a_container_tab_can_return_to_default_with_containers_off(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.active();
    let state = browser.state();
    let window = &state.windows[&browser.window];
    assert!(!state.settings.containers_enabled);
    assert!(find(&tab_menu(&browser, &tab), &["Move to Container"]).is_none());
    assert!(find(&new_tab_menu(&browser), &["New Tab in Container"]).is_none());
    let container = state.profiles[&window.profile_id].containers[0].id.clone();
    assign(&browser, cx, &tab, container);
    open_move_menu(&browser, cx, &tab);
    browser.click(cx, "menu-container:default");
    assert!(browser.state().tabs[&tab].container_id.is_none());
    assert!(find(&tab_menu(&browser, &tab), &["Move to Container"]).is_none());
}

#[gpui::test]
fn move_to_container_lists_default_and_checks_the_current_one(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    remove_defaults(&browser, cx);
    let tab = browser.active();
    let bank = create(&browser, cx, &tab, "Bank");
    create(&browser, cx, &tab, "Shop");

    let menu = tab_menu(&browser, &tab);
    let items = children(&menu, &["Move to Container"]);
    assert_eq!(titles(items), ["Default", "Bank", "Shop"]);
    assert_eq!(checked_titles(items), ["Default"]);

    assign(&browser, cx, &tab, bank);
    let menu = tab_menu(&browser, &tab);
    let items = children(&menu, &["Move to Container"]);
    assert_eq!(checked_titles(items), ["Bank"]);
}

#[gpui::test]
fn move_to_container_dispatches_the_move_action(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    remove_defaults(&browser, cx);
    let tab = browser.active();
    let bank = create(&browser, cx, &tab, "Bank");
    let menu = tab_menu(&browser, &tab);
    match find(&menu, &["Move to Container", "Bank"]) {
        Some(MenuEntry::Item(item)) => assert!(matches!(
            item.msgs.as_slice(),
            [Msg::Store(Action::MoveTabToContainer { container: Some(id), .. })] if *id == bank
        )),
        other => panic!("bank entry: {other:?}"),
    }
}

#[gpui::test]
fn the_new_tab_menu_lists_containers(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    remove_defaults(&browser, cx);
    let tab = browser.active();
    let bank = create(&browser, cx, &tab, "Bank");
    let menu = new_tab_menu(&browser);
    let items = children(&menu, &["New Tab in Container"]);
    assert_eq!(titles(items), ["Default", "Bank"]);
    assert!(checked_titles(items).is_empty());
    match find(&menu, &["New Tab in Container", "Bank"]) {
        Some(MenuEntry::Item(item)) => assert!(matches!(
            item.msgs.as_slice(),
            [Msg::Store(Action::OpenInContainer { container: Some(id), .. })] if *id == bank
        )),
        other => panic!("bank entry: {other:?}"),
    }
}

#[gpui::test]
fn the_indicator_shows_only_for_tabs_with_a_container(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let plain = browser.active();
    let boxed = browser.new_tab(cx, "https://example.com/");
    let bank = create(&browser, cx, &boxed, "Bank");
    assign(&browser, cx, &boxed, bank);
    browser.settle_rows(cx);

    let state = browser.state();
    let mark = |id: &TabId| {
        let tab = state.tab(id.as_str()).expect("tab");
        crate::sidebar::row_look::container_mark(&state, tab)
    };
    assert!(mark(&plain).is_none());
    assert!(mark(&boxed).is_some());

    let mut wash = |id: &TabId| {
        let selector: &'static str = Box::leak(format!("tab-container:{id}").into_boxed_str());
        browser.bounds(cx, selector)
    };
    assert!(wash(&plain).is_none());
    assert!(wash(&boxed).is_some());
    enable(&browser, cx, false);
    browser.settle_rows(cx);
    assert!(
        browser
            .bounds(
                cx,
                Box::leak(format!("tab-container:{boxed}").into_boxed_str())
            )
            .is_some()
    );
    let state = browser.state();
    assert!(crate::sidebar::row_look::container_mark(&state, &state.tabs[&boxed]).is_some());
}

#[gpui::test]
fn the_selected_strip_tab_wears_its_container_on_its_own_surface(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.set_tab_layout(cx, ardia_state::model::TabLayout::Top);
    let boxed = browser.new_tab(cx, "https://example.com/");
    let resting = browser.new_tab(cx, "https://example.org/");
    let bank = create(&browser, cx, &boxed, "Bank");
    for tab in [&boxed, &resting] {
        assign(&browser, cx, tab, bank.clone());
    }
    browser.activate_tab(cx, &boxed);
    let leak = |prefix: &str, id: &TabId| -> &'static str {
        Box::leak(format!("{prefix}:{id}").into_boxed_str())
    };
    for (enabled, style) in [true, false]
        .into_iter()
        .flat_map(|enabled| ["tint", "glossy", "lines"].map(|style| (enabled, style)))
    {
        browser.patch(
            cx,
            SettingsPatch::new()
                .set("containersEnabled", enabled)
                .set("containerIndicator", style),
        );
        browser.redraw(cx);
        assert!(
            browser
                .bounds(cx, leak("strip-container", &boxed))
                .is_none(),
            "{style}: the selected chip draws no second wash over its surface"
        );
        let body = browser.drawn(cx, "strip-selected-body");
        let wash = browser.bounds(cx, "strip-selected-container");
        match style {
            "tint" => assert!(wash.is_none(), "tint rides in the surface fills"),
            "glossy" => assert_eq!(wash, Some(body), "glossy fills the surface exactly"),
            _ => {
                let line = wash.expect("the selected chip's line");
                assert_eq!(
                    line.left(),
                    body.left(),
                    "the line starts on the surface edge"
                );
                assert!(line.top() > body.top() && line.bottom() < body.bottom());
            }
        }
        let chip = browser.drawn(cx, leak("strip-tab", &resting));
        let resting_wash = browser.drawn(cx, leak("strip-container", &resting));
        assert_eq!(
            resting_wash.left(),
            chip.left(),
            "{style}: the wash starts on the chip"
        );
        if style != "lines" {
            assert_eq!(
                resting_wash.size.width, chip.size.width,
                "{style}: the wash spans the hover pill"
            );
            assert!(resting_wash.top() > chip.top() && resting_wash.bottom() < chip.bottom());
        }
    }
}

#[gpui::test]
fn container_swatches_sit_beside_aligned_names_and_keep_their_colour_when_checked(
    cx: &mut TestAppContext,
) {
    use crate::primitives::icons::Icon;
    use ardia_theme::layout::panel;
    let browser = Browser::open(cx);
    remove_defaults(&browser, cx);
    let tab = browser.active();
    let bank = create(&browser, cx, &tab, "Bank");
    let shop = create(&browser, cx, &tab, "Shop");
    let work = create(&browser, cx, &tab, "Work");
    assign(&browser, cx, &tab, bank.clone());
    match find(&tab_menu(&browser, &tab), &["Move to Container"]) {
        Some(MenuEntry::Submenu(sub)) => assert_eq!(sub.icon, Some(Icon::Layers)),
        other => panic!("Move to Container: {other:?}"),
    }
    open_move_menu(&browser, cx, &tab);
    let selector = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let default = browser.drawn(cx, "menu-container:default:title");
    for (id, name) in [(&bank, "Bank"), (&shop, "Shop"), (&work, "Work")] {
        let row = format!("menu-container:{}", id.as_str());
        let title = browser.drawn(cx, selector(format!("{row}:title")));
        assert_eq!(title.left(), default.left(), "{name} lines up with Default");
        let column = browser.drawn(cx, selector(row.clone())).left()
            + gpui::px(panel::ROW_PADDING + panel::ICON_SLOT);
        assert!(
            title.left() >= column,
            "{name}'s title {title:?} starts after the icon column at {column:?}"
        );
        let swatch = browser.drawn(cx, selector(format!("{row}:swatch")));
        assert!(
            swatch.right() < title.left(),
            "{name}'s swatch {swatch:?} clears its title {title:?}"
        );
    }
    let row = format!("menu-container:{}", bank.as_str());
    let check = browser.drawn(cx, selector(format!("{row}:check")));
    let swatch = browser.drawn(cx, selector(format!("{row}:swatch")));
    let gap = crate::primitives::controls::MENU_ROW_CHECK_GAP
        + (panel::ICON_SLOT - crate::primitives::controls::MENU_ROW_SWATCH) / 2.0;
    assert_eq!(
        swatch.left() - check.right(),
        gpui::px(gap),
        "the check {check:?} sits just left of the swatch {swatch:?}, as on macOS"
    );
}
