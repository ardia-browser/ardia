use ardia_state::actions::Action;
use ardia_state::model::Orientation;
use ardia_state::splits::SplitSide;
use ardia_state::TabId;
use gpui::TestAppContext;

use super::support::Browser;
use crate::msg::Msg;

fn opt_click(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::PickTabIntoSplit(tab.clone()), window, cx)
        })
        .expect("open");
    cx.run_until_parked();
}

#[gpui::test]
fn opt_clicking_another_tab_opens_a_horizontal_split_with_the_active_tab(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let a = browser.active();
    let b = browser.new_tab(cx, "https://b.example");
    browser.act(cx, Action::ActivateTab { tab: a.clone() });
    opt_click(&browser, cx, &b);
    let state = browser.state();
    let split = state.split_of(a.as_str()).expect("a split formed");
    assert_eq!(split.orientation, Orientation::Vertical);
    assert!(split.contains(a.as_str()) && split.contains(b.as_str()));
    assert_eq!(browser.active(), b);
}

#[gpui::test]
fn opt_clicking_the_active_tab_opens_a_horizontal_split_with_the_same_url(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let a = browser.active();
    let url = browser
        .state()
        .tab(a.as_str())
        .map(|tab| tab.url.clone())
        .expect("the active tab");
    opt_click(&browser, cx, &a);
    let state = browser.state();
    let split = state.split_of(a.as_str()).expect("a split formed");
    assert_eq!(split.orientation, Orientation::Vertical);
    let panes = split.tab_ids();
    assert_eq!(panes.len(), 2);
    assert!(panes.iter().any(|id| id == &a));
    let other = panes.iter().find(|id| *id != &a).expect("the copy");
    assert_eq!(
        state.tab(other.as_str()).map(|tab| tab.url.as_str()),
        Some(url.as_str())
    );
}

#[gpui::test]
fn opt_clicking_a_tab_when_the_split_is_full_keeps_the_split_and_toasts(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let a = browser.active();
    let b = browser.new_tab(cx, "https://b.example");
    let c = browser.new_tab(cx, "https://c.example");
    let d = browser.new_tab(cx, "https://d.example");
    browser.act(cx, Action::ActivateTab { tab: a.clone() });
    browser.act(
        cx,
        Action::DropIntoSplit {
            tab: b.clone(),
            anchor: a.clone(),
            side: SplitSide::Bottom,
        },
    );
    browser.act(
        cx,
        Action::DropIntoSplit {
            tab: c.clone(),
            anchor: a.clone(),
            side: SplitSide::Bottom,
        },
    );
    browser.act(cx, Action::ActivateTab { tab: a.clone() });
    opt_click(&browser, cx, &d);
    let state = browser.state();
    let split = state.split_of(a.as_str()).expect("the split stays");
    assert!(split.contains(a.as_str()) && split.contains(b.as_str()) && split.contains(c.as_str()));
    assert!(!split.contains(d.as_str()));
    let toasts = &state
        .window(browser.window.as_str())
        .expect("window")
        .chrome
        .toasts;
    assert!(
        toasts
            .iter()
            .any(|toast| toast.message.starts_with("Cannot Add New Pane")),
        "a full split toasts"
    );
}
