use ardia_state::model::TabPin;
use ardia_state::windows::{CommandBarPlacementState, CommandBarState, NewTabTarget, WindowKind};
use ardia_state::{Action, TabId, WindowId};
use gpui::TestAppContext;

use super::support::{Browser, active_profile};
use crate::mock::HostCall;

fn other_window_with(browser: &Browser, cx: &mut TestAppContext, url: &str) -> (WindowId, TabId) {
    let other = browser
        .host
        .open_window(WindowKind::Main, Some(url))
        .expect("a second window");
    browser.act(
        cx,
        Action::FocusWindow {
            window: browser.window.clone(),
        },
    );
    let state = browser.state();
    let tab = state
        .active_tab(other.as_str())
        .map(|t| t.id.clone())
        .expect("the second window shows its tab");
    (other, tab)
}

fn bar_into_blank(browser: &Browser, cx: &mut TestAppContext) -> TabId {
    let blank = browser.new_tab(cx, "");
    browser.act(
        cx,
        Action::SetCommandBar {
            window: browser.window.clone(),
            state: CommandBarState {
                open: true,
                initial_text: String::new(),
                new_tab: Some(NewTabTarget::Into(blank.clone())),
                placement: CommandBarPlacementState::Centred,
            },
        },
    );
    assert!(browser.view(cx, |view| view.panel().is_open()));
    blank
}

fn raised(browser: &Browser) -> Vec<WindowId> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::RaiseWindow(window) => Some(window),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn switch_to_tab_in_another_window_brings_that_window_forward(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let (other, x) = other_window_with(&browser, cx, "https://x.example/");
    let blank = bar_into_blank(&browser, cx);
    browser.typed(cx, "x.example");
    browser.keys(cx, "enter");
    let state = browser.state();
    assert_eq!(
        state.active_tab(other.as_str()).map(|t| t.id.clone()),
        Some(x),
        "the picked tab is the one its window shows"
    );
    assert_eq!(
        state.focus_order.first(),
        Some(&other),
        "the window holding the picked tab becomes the focused window, as the old app's switchToTab did"
    );
    assert_eq!(
        raised(&browser),
        vec![other],
        "the host brings it on screen"
    );
    assert_eq!(
        state
            .active_tab(browser.window.as_str())
            .map(|t| t.id.clone()),
        Some(blank),
        "the old app keeps the blank tab the bar was opened on, so the window it leaves doesn't fall back to another tab"
    );
}

#[gpui::test]
fn switch_to_tab_in_the_same_window_raises_nothing(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let here = browser.new_tab(cx, "https://here.example/");
    let blank = bar_into_blank(&browser, cx);
    browser.typed(cx, "here.example");
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), here);
    assert!(browser.state().tab(blank.as_str()).is_none());
    assert_eq!(browser.state().focus_order.first(), Some(&browser.window));
    assert!(raised(&browser).is_empty());
}

#[gpui::test]
fn return_switches_to_a_renamed_pinned_tab_instead_of_completing_its_site(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = active_profile(&browser);
    for _ in 0..5 {
        browser.act(
            cx,
            Action::RecordVisit {
                profile: profile.clone(),
                url: "https://mail.example.com/".into(),
                title: "Example Mail".into(),
                favicon: None,
            },
        );
    }
    let pinned = browser.new_tab(cx, "https://mail.example.com/u/0/#inbox");
    browser.act(
        cx,
        Action::RenameTab {
            tab: pinned.clone(),
            title: Some("Work mail".into()),
        },
    );
    browser.set_pin(cx, &pinned, Some(TabPin::Row));
    for typed in ["mail", "work"] {
        let blank = bar_into_blank(&browser, cx);
        let tabs = browser.tab_count();
        browser.typed(cx, typed);
        browser.keys(cx, "enter");
        assert_eq!(browser.active(), pinned, "{typed}");
        assert_eq!(browser.tab_count(), tabs - 1, "{typed}");
        assert!(
            browser.state().tab(blank.as_str()).is_none(),
            "{typed}: blank tab should be discarded"
        );
    }
}

#[gpui::test]
fn switch_to_tab_from_new_tab_hero_discards_the_blank_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let target = browser.new_tab(cx, "https://x.com/");
    let _other = browser.new_tab(cx, "https://other.example/");
    let count = browser.tab_count();
    let closed_before = browser.state().closed.tabs.len();
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    let blank = browser.active();
    assert_ne!(blank, target);
    assert!(browser.view(cx, |view| view.panel().is_hero()));
    browser.typed(cx, "x.c");
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(blank.as_str()).is_none());
    assert_eq!(browser.tab_count(), count);
    assert_eq!(browser.state().closed.tabs.len(), closed_before);
    assert!(!browser.view(cx, |view| view.panel().is_open()));
}

#[gpui::test]
fn picking_switch_to_tab_row_from_new_tab_hero_discards_the_blank_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let target = browser.new_tab(cx, "https://x.com/");
    let _other = browser.new_tab(cx, "https://other.example/");
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new().set("commandBarSwitchToTab", false),
    );
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    let blank = browser.active();
    browser.typed(cx, "x.c");
    let switch_row = browser
        .view(cx, |view| {
            view.panel().result.items.iter().position(|item| {
                matches!(
                    item,
                    ardia_state::omnibox::suggest::Suggestion::Page {
                        tab_id: Some(id),
                        ..
                    } if *id == target
                )
            })
        })
        .expect("a Switch to Tab row for x.com");
    browser.update(cx, |view, window, cx| {
        view.panel_msg(crate::omnibox::PanelMsg::Pick(switch_row), window, cx);
    });
    browser.redraw(cx);
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(blank.as_str()).is_none());
}

#[gpui::test]
fn switch_to_tab_from_new_tab_to_a_top_app_opens_no_replacement_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let top_app = browser.active();
    browser.set_pin(cx, &top_app, Some(TabPin::TILE));
    browser.redraw(cx);
    let count = browser.tab_count();
    let blank = bar_into_blank(&browser, cx);
    browser.typed(cx, "example.com/docs/start");
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert_eq!(browser.active(), top_app);
    assert!(browser.state().tab(blank.as_str()).is_none());
    assert_eq!(browser.tab_count(), count);
}

#[gpui::test]
fn switch_to_tab_from_an_earlier_blank_tab_discards_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let target = browser.new_tab(cx, "https://docs.example/");
    let _other = browser.new_tab(cx, "https://other.example/");
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    let blank = browser.active();
    browser.activate_tab(cx, &target);
    browser.activate_tab(cx, &blank);
    browser.redraw(cx);
    browser.typed(cx, "docs.example");
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(blank.as_str()).is_none());
}

#[gpui::test]
fn switch_to_tab_keeps_loaded_pinned_and_grouped_source_tabs(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let target = browser.new_tab(cx, "https://target.example/");
    let loaded = browser.new_tab(cx, "https://keep.example/");
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "target.example");
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(loaded.as_str()).is_some());

    let pinned_blank = browser.new_tab(cx, "");
    browser.set_pin(cx, &pinned_blank, Some(TabPin::Row));
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "target.example");
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(pinned_blank.as_str()).is_some());

    let grouped_blank = browser.new_tab(cx, "");
    browser.act(
        cx,
        Action::CreateGroup {
            tabs: vec![grouped_blank.clone()],
            name: "Group".into(),
        },
    );
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "target.example");
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), target);
    assert!(browser.state().tab(grouped_blank.as_str()).is_some());
}

#[gpui::test]
fn picking_a_tab_from_sidebar_search_in_another_window_brings_it_forward(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let (other, x) = other_window_with(&browser, cx, "https://x.example/");
    browser.update(cx, |view, window, cx| {
        view.handle(crate::msg::Msg::SwitchToTab(x.clone()), window, cx)
    });
    cx.run_until_parked();
    let state = browser.state();
    assert_eq!(
        state.active_tab(other.as_str()).map(|t| t.id.clone()),
        Some(x)
    );
    assert_eq!(state.focus_order.first(), Some(&other));
    assert_eq!(raised(&browser), vec![other]);
}
