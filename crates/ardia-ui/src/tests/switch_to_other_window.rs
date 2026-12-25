use ardia_state::model::TabPin;
use ardia_state::windows::{CommandBarPlacementState, CommandBarState, NewTabTarget, WindowKind};
use ardia_state::{Action, TabId, WindowId};
use gpui::TestAppContext;

use super::support::{Browser, active_profile, leak};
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
    bar_into_blank(&browser, cx);
    browser.typed(cx, "here.example");
    browser.keys(cx, "enter");
    assert_eq!(browser.active(), here);
    assert_eq!(browser.state().focus_order.first(), Some(&browser.window));
    assert!(raised(&browser).is_empty());
}

#[gpui::test]
fn command_bar_prefers_matching_tab_copy_in_its_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let (other, remote) = other_window_with(&browser, cx, "https://x.example/");
    browser.set_pin(cx, &remote, Some(TabPin::Row));
    let state = browser.state();
    let remote_pin = state.tab(remote.as_str()).unwrap().pin_key();
    let local = state
        .tabs
        .values()
        .find(|tab| tab.window_id == browser.window && tab.pin_key() == remote_pin)
        .map(|tab| tab.id.clone())
        .expect("the pinned tab is mirrored into the command bar's window");
    assert_eq!(
        crate::switch_tab::tab_in_window(&state, &remote, &browser.window),
        local,
        "the selected shared tab resolves to its copy in the command bar window"
    );
    assert_eq!(
        browser.view(cx, |view| view.window_id.clone()),
        browser.window,
        "the command bar belongs to the expected window"
    );
    let blank = bar_into_blank(&browser, cx);
    browser.act(
        cx,
        Action::FocusWindow {
            window: other.clone(),
        },
    );

    browser.typed(cx, "x.example");
    let remote_index = browser.view(cx, |view| {
        view.panel()
            .result
            .items
            .iter()
            .position(|row| {
                matches!(
                    row,
                    ardia_state::omnibox::suggest::Suggestion::Page {
                        tab_id: Some(id),
                        ..
                    } if id == &remote
                )
            })
            .expect("the remote copy appears in the suggestions")
    });
    let mut visual = browser.visual(cx);
    visual.run_until_parked();
    let row = visual
        .debug_bounds(leak(format!("suggestion-{remote_index}")))
        .expect("the remote copy's suggestion row");
    visual.simulate_click(row.center(), gpui::Modifiers::none());
    visual.run_until_parked();

    let state = browser.state();
    let active = state
        .active_tab(browser.window.as_str())
        .expect("the selected shared tab is active in the command bar window");
    assert_eq!(active.id, remote);
    assert_eq!(active.window_id, browser.window);
    let other_active = state
        .active_tab(other.as_str())
        .expect("the other window keeps an active tab");
    assert_ne!(other_active.id, remote);
    assert_eq!(other_active.window_id, other);
    assert_eq!(
        state.tab(local.as_str()).map(|tab| tab.window_id.clone()),
        Some(other),
        "the mirrored tab copy moves to the other window"
    );
    assert_eq!(state.focus_order.first(), Some(&browser.window));
    assert_eq!(raised(&browser), vec![browser.window.clone()]);
    assert_eq!(state.tab(blank.as_str()).map(|t| t.url.as_str()), Some(""));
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
        assert_eq!(browser.tab_count(), tabs, "{typed}");
        let blank_url = browser
            .state()
            .tab(blank.as_str())
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
        assert!(
            !blank_url.contains("mail.example.com"),
            "{typed}: {blank_url}"
        );
    }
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
