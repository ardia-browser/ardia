use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::TestAppContext;

use super::support::Browser;

fn look(doc: serde_json::Value) -> Option<ardia_theme::theme_look::ThemeLook> {
    let mut problems = Vec::new();
    let look = ardia_theme::theme_look::parse_look(
        "t.json",
        doc.as_object().expect("an object"),
        &mut problems,
    );
    assert!(problems.is_empty(), "{problems:?}");
    look
}

struct ThreadLook;

impl Drop for ThreadLook {
    fn drop(&mut self) {
        ardia_theme::theme_look::set_thread_look(None);
    }
}

fn wear(doc: serde_json::Value) -> ThreadLook {
    ardia_theme::theme_look::set_thread_look(Some(look(doc)));
    ThreadLook
}

#[gpui::test]
fn a_themes_layout_hides_the_sidebar_parts_it_names(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Work".into(),
            color: Some(ardia_theme::ProfileColor::Blue),
            icon: None,
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "new-tab-row").is_some());
    assert!(browser.bounds(cx, "profile-indicator").is_some());
    let _look = wear(serde_json::json!({"layout": {"hide": ["newTab", "profile"]}}));
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "new-tab-row").is_none(),
        "the New Tab row stayed"
    );
    assert!(
        browser.bounds(cx, "profile-indicator").is_none(),
        "the profile name stayed"
    );
}

#[gpui::test]
fn a_themes_layout_moves_the_sidebar_field_to_the_bottom_or_hides_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("addressBar", "sidebar"),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    let top = browser
        .bounds(cx, "arc-address")
        .expect("the sidebar field");
    {
        let _look = wear(serde_json::json!({"layout": {"addressField": "bottom"}}));
        browser.redraw(cx);
        let bottom = browser
            .bounds(cx, "arc-address")
            .expect("the field at the bottom");
        let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
        assert!(
            bottom.top() > top.top() + gpui::px(200.0)
                && bottom.bottom() <= sidebar.bottom() + gpui::px(0.5),
            "{bottom:?} isn't at the bottom of {sidebar:?} (it was at {top:?})"
        );
    }
    let _look = wear(serde_json::json!({"layout": {"hide": ["addressField"]}}));
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "arc-address").is_none(),
        "the hidden field still shows"
    );
}

struct SteppedMotion;

impl SteppedMotion {
    fn new() -> Self {
        crate::sidebar::motion_clock::step_by_hand();
        Self
    }
}

impl Drop for SteppedMotion {
    fn drop(&mut self) {
        crate::sidebar::motion_clock::run_freely();
    }
}

fn landing_with_new_tab(cx: &mut TestAppContext, hidden: bool, position: &str, floating: bool) {
    use gpui::{Modifiers, MouseButton, VisualTestContext, point, px};

    let _clock = SteppedMotion::new();
    let browser = Browser::open(cx);
    let _look =
        wear(serde_json::json!({"layout": {"hide": if hidden { vec!["newTab"] } else { vec![] }}}));
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("newTabButtonPosition", position),
            from_sync: false,
        },
    );
    browser.new_tab(cx, "https://first.test/");
    let tab = browser.new_tab(cx, "https://second.test/");
    browser.settle_rows(cx);
    if floating {
        let page = browser.bounds(cx, "page").expect("the page").center();
        browser.keys(cx, "cmd-s");
        browser
            .handle
            .update(cx, |view, _, _| view.dock.snap(0.0))
            .expect("the window");
        browser.redraw(cx);
        let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(page, None, Modifiers::none());
        visual.simulate_mouse_move(point(px(1.), page.y), None, Modifiers::none());
        visual.run_until_parked();
        browser
            .handle
            .update(cx, |view, _, _| view.peek.snap(1.0))
            .expect("the window");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "peek-sidebar").is_some());
    }
    assert_eq!(browser.bounds(cx, "new-tab-row").is_none(), hidden);
    let row = super::support::tab_row(&browser, cx, &tab);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(row.center(), MouseButton::Left, Modifiers::none());
    for (dx, dy) in [(0., -12.), (30., -6.), (30., 0.), (0., 0.), (0., 0.)] {
        visual.simulate_mouse_move(
            row.center() + point(px(dx), px(dy)),
            MouseButton::Left,
            Modifiers::none(),
        );
        visual.run_until_parked();
    }
    super::support::release(&mut visual, row.center());
    assert!(
        crate::sidebar::drag_motion::row_room(browser.window.as_str(), &tab)
            .is_some_and(|r| r.hidden)
    );
    let ghost = browser
        .bounds(cx, "sidebar-landing-ghost")
        .expect("the landing ghost replaces the hidden row");
    assert!((ghost.left() - row.left()).abs() < px(1.));
    assert!(
        (ghost.top() - row.top()).abs() < row.size.height,
        "{ghost:?} should land near {row:?}"
    );
    crate::sidebar::motion_clock::advance(std::time::Duration::from_millis(250));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "sidebar-landing-ghost").is_none());
    assert!(
        !crate::sidebar::drag_motion::row_room(browser.window.as_str(), &tab)
            .is_some_and(|r| r.hidden)
    );
}

#[gpui::test]
fn a_drop_lands_when_the_theme_hides_new_tab(cx: &mut TestAppContext) {
    landing_with_new_tab(cx, true, "bottom", false);
}

#[gpui::test]
fn a_drop_lands_with_new_tab_at_the_top(cx: &mut TestAppContext) {
    landing_with_new_tab(cx, false, "top", false);
}

#[gpui::test]
fn a_drop_lands_with_new_tab_at_the_bottom(cx: &mut TestAppContext) {
    landing_with_new_tab(cx, false, "bottom", false);
}

#[gpui::test]
fn a_drop_lands_in_a_floating_sidebar_without_new_tab(cx: &mut TestAppContext) {
    landing_with_new_tab(cx, true, "bottom", true);
}
