use ardia_state::model::{Orientation, TabLayout, TabPin};
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, GroupPatch, TabId};
use gpui::accesskit::{Action as A11yAction, NodeId, Role};
use gpui::{
    AnyWindowHandle, Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, px,
};

use super::support::{Browser, tab_row};
use super::usage_sharing::sharing_on;
use crate::press_telemetry::take_tab_presses;

fn selector(prefix: &str, tab: &TabId) -> &'static str {
    Box::leak(format!("{prefix}:{}", tab.as_str()).into_boxed_str())
}

fn set(browser: &Browser, cx: &mut TestAppContext, key: &str, value: serde_json::Value) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set(key, value),
            from_sync: false,
        },
    );
    browser.redraw(cx);
}

fn close_on_left(browser: &Browser, cx: &mut TestAppContext) {
    set(browser, cx, "tabCloseButtonSide", "left".into());
}

fn hover(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn press(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>, modifiers: Modifiers) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Left, modifiers);
    visual.simulate_mouse_up(at, MouseButton::Left, modifiers);
    visual.run_until_parked();
    browser.redraw(cx);
}

fn page(browser: &Browser, cx: &mut TestAppContext) -> Point<Pixels> {
    browser.bounds(cx, "page").expect("the page").center()
}

fn bounds(browser: &Browser, cx: &mut TestAppContext, name: &'static str) -> Bounds<Pixels> {
    browser
        .bounds(cx, name)
        .unwrap_or_else(|| panic!("{name} is drawn"))
}

fn row_close(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> Point<Pixels> {
    let at = tab_row(browser, cx, tab).center();
    hover(browser, cx, at);
    bounds(browser, cx, "row-close").center()
}

fn selected(browser: &Browser) -> Vec<TabId> {
    browser
        .state()
        .window(browser.window.as_str())
        .map(|w| w.chrome.selection.clone())
        .unwrap_or_default()
}

fn counted(field: &str) -> u64 {
    take_tab_presses()
        .and_then(|sent| sent.get(field).and_then(serde_json::Value::as_u64))
        .unwrap_or(0)
}

#[gpui::test]
fn on_the_left_a_hovered_row_draws_its_close_button_on_its_icon_and_nothing_moves(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    close_on_left(&browser, cx);
    let tab = browser.new_tab(
        cx,
        "https://example.org/a-page-with-a-title-long-enough-to-fade-out",
    );
    browser.new_tab(cx, "https://example.net/");
    for minimal in [false, true] {
        set(&browser, cx, "minimalismMode", minimal.into());
        browser.settle_rows(cx);
        let icon = bounds(&browser, cx, selector("tab-icon", &tab));
        let end = bounds(&browser, cx, selector("row-end", &tab));
        assert!(
            browser.bounds(cx, "row-close").is_none(),
            "the close button waits for the pointer"
        );
        let at = tab_row(&browser, cx, &tab).center();
        hover(&browser, cx, at);
        let close = bounds(&browser, cx, "row-close");
        assert_eq!(
            close.center(),
            icon.center(),
            "the close button is centred on the icon with minimalism {minimal}"
        );
        assert_eq!(close.size.width, px(crate::sidebar::row_look::CLOSE_BOX));
        assert_eq!(bounds(&browser, cx, selector("tab-icon", &tab)), icon);
        assert_eq!(
            bounds(&browser, cx, selector("row-end", &tab)),
            end,
            "the title keeps its room"
        );
        let at = page(&browser, cx);
        hover(&browser, cx, at);
        assert!(
            browser.bounds(cx, "row-close").is_none(),
            "leaving hides the close button"
        );
    }
}

#[gpui::test]
fn on_the_right_a_hovered_row_still_gives_its_close_button_room_and_counts_its_press(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("close-side-right");
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    let icon = bounds(&browser, cx, selector("tab-icon", &tab));
    let end = bounds(&browser, cx, selector("row-end", &tab));
    let at = row_close(&browser, cx, &tab);
    assert!(at.x > icon.right(), "the close button is at the row's end");
    assert!(
        bounds(&browser, cx, selector("row-end", &tab)).left() < end.left(),
        "the right-hand close button takes room from the title, as before"
    );
    let _ = take_tab_presses();
    press(&browser, cx, at, Modifiers::none());
    assert!(browser.state().tab(tab.as_str()).is_none());
    assert_eq!(counted("close_button_right"), 1);
    drop(sharing);
}

#[gpui::test]
fn on_the_left_a_plain_press_closes_and_a_modified_one_selects_without_counting(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("close-side-rows");
    let browser = Browser::open(cx);
    close_on_left(&browser, cx);
    let a = browser.new_tab(cx, "https://a.example/");
    let b = browser.new_tab(cx, "https://b.example/");
    let c = browser.new_tab(cx, "https://c.example/");
    let d = browser.new_tab(cx, "https://d.example/");
    browser.settle_rows(cx);
    let _ = take_tab_presses();
    for (tab, modifiers) in [
        (&a, Modifiers::command()),
        (&c, Modifiers::control()),
        (&b, Modifiers::shift()),
    ] {
        let at = row_close(&browser, cx, tab);
        press(&browser, cx, at, modifiers);
        assert!(
            browser.state().tab(tab.as_str()).is_some(),
            "a {modifiers:?} press selects, not closes"
        );
        assert!(
            selected(&browser).contains(tab),
            "a {modifiers:?} press adds the tab to {:?}",
            selected(&browser)
        );
    }
    assert_eq!(counted("close_button_left"), 0, "selecting isn't a close");
    let at = row_close(&browser, cx, &d);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::command());
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert!(
        browser.state().tab(d.as_str()).is_some(),
        "letting go of command before the button doesn't turn the select into a close"
    );
    let at = row_close(&browser, cx, &d);
    press(&browser, cx, at, Modifiers::none());
    assert!(
        browser.state().tab(d.as_str()).is_none(),
        "a plain press closes"
    );
    assert_eq!(counted("close_button_left"), 1);
    drop(sharing);
}

fn away_pin_on_the_left(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    close_on_left(&browser, cx);
    let tab = browser.new_tab(cx, "https://away.example/");
    browser.new_tab(cx, "https://other.example/");
    browser.act(
        cx,
        Action::PinTabs {
            tabs: vec![tab.clone()],
            pin: Some(TabPin::Row),
        },
    );
    browser.act(
        cx,
        Action::SetPinnedUrl {
            tab: tab.clone(),
            url: Some("https://home.example/".to_owned()),
        },
    );
    browser.settle_rows(cx);
    (browser, tab)
}

fn url_of(browser: &Browser, tab: &TabId) -> Option<String> {
    browser.state().tab(tab.as_str()).map(|t| t.url.clone())
}

#[gpui::test]
fn on_the_left_back_to_pinned_url_keeps_its_room_at_the_row_end(cx: &mut TestAppContext) {
    let (browser, tab) = away_pin_on_the_left(cx);
    let end = bounds(&browser, cx, selector("row-end", &tab));
    assert!(
        browser.bounds(cx, "row-reset").is_none(),
        "nothing is drawn in its room at rest"
    );
    let at = tab_row(&browser, cx, &tab).center();
    hover(&browser, cx, at);
    assert_eq!(
        bounds(&browser, cx, selector("row-end", &tab)),
        end,
        "the title keeps its room"
    );
    let reset = bounds(&browser, cx, "row-reset");
    assert!(end.contains(&reset.center()), "it shows in the kept room");
    assert!(reset.left() > bounds(&browser, cx, "row-close").right());
    press(&browser, cx, reset.center(), Modifiers::none());
    assert_eq!(
        url_of(&browser, &tab),
        Some("https://home.example/".to_owned())
    );
}

#[gpui::test]
fn on_the_left_back_to_pinned_url_waits_with_the_close_button_while_the_list_scrolls(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = away_pin_on_the_left(cx);
    let window = browser.window.as_str().to_owned();
    crate::sidebar::motion_clock::step_by_hand();
    crate::sidebar::scroll_hold::note_scrolled(&window, crate::sidebar::motion_clock::now());
    let at = tab_row(&browser, cx, &tab).center();
    hover(&browser, cx, at);
    assert!(browser.bounds(cx, "row-close").is_none());
    assert!(
        browser.bounds(cx, "row-reset").is_none(),
        "the row's end waits with the close button while the list moves"
    );
    let settle = crate::sidebar::scroll_hold::ROWS_SETTLE + std::time::Duration::from_millis(30);
    crate::sidebar::motion_clock::advance(settle);
    cx.executor().advance_clock(settle);
    cx.run_until_parked();
    browser.redraw(cx);
    crate::sidebar::motion_clock::run_freely();
    assert!(browser.bounds(cx, "row-close").is_some());
    assert!(browser.bounds(cx, "row-reset").is_some());
}

#[gpui::test]
fn on_the_left_a_press_where_back_to_pinned_url_hid_after_typing_selects_the_row(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = away_pin_on_the_left(cx);
    let at = tab_row(&browser, cx, &tab).center();
    hover(&browser, cx, at);
    let reset = bounds(&browser, cx, "row-reset").center();
    hover(&browser, cx, reset);
    browser.keys(cx, "escape");
    browser.redraw(cx);
    press(&browser, cx, reset, Modifiers::none());
    assert_eq!(
        url_of(&browser, &tab),
        Some("https://away.example/".to_owned()),
        "a press where the hidden button was doesn't go home"
    );
    assert_eq!(browser.active(), tab, "it selects the row");
}

fn reset_buttons(
    browser: &Browser,
    cx: &mut TestAppContext,
) -> Vec<(NodeId, Option<gpui::accesskit::Rect>)> {
    let window: AnyWindowHandle = browser.handle.into();
    window
        .update(cx, |_, window, _| window.activate_a11y_for_tests())
        .expect("open");
    cx.run_until_parked();
    window
        .update(cx, |_, window, cx| {
            window.refresh();
            cx.refresh_windows();
        })
        .expect("open");
    cx.run_until_parked();
    window
        .update(cx, |_, window, _| window.a11y_tree_for_tests())
        .expect("open")
        .expect("an accessibility tree")
        .nodes
        .iter()
        .filter(|(_, node)| {
            node.role() == Role::Button
                && node
                    .label()
                    .is_some_and(|label| label.starts_with("Back to Pinned URL"))
        })
        .map(|(id, node)| (*id, node.bounds()))
        .collect()
}

#[gpui::test]
fn on_the_left_back_to_pinned_url_is_one_button_assistive_technology_can_press(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = away_pin_on_the_left(cx);
    let away = page(&browser, cx);
    hover(&browser, cx, away);
    let resting = reset_buttons(&browser, cx);
    assert_eq!(resting.len(), 1, "one Back to Pinned URL button at rest");
    assert!(
        resting[0]
            .1
            .is_some_and(|rect| rect.x1 > rect.x0 && rect.y1 > rect.y0),
        "it has room on screen at rest"
    );
    let at = tab_row(&browser, cx, &tab).center();
    hover(&browser, cx, at);
    assert!(
        browser.bounds(cx, "row-reset").is_some(),
        "the ↩ is drawn while the row is pointed at"
    );
    let pointed = reset_buttons(&browser, cx);
    assert_eq!(pointed.len(), 1, "still one while the row is pointed at");
    assert_eq!(pointed[0].0, resting[0].0, "the same button");
    browser.keys(cx, "escape");
    let typed = reset_buttons(&browser, cx);
    assert_eq!(typed.len(), 1, "and after typing");
    assert_eq!(typed[0].0, resting[0].0, "the same button");
    let window: AnyWindowHandle = browser.handle.into();
    window
        .update(cx, |_, window, cx| {
            window.perform_a11y_action_for_tests(typed[0].0, A11yAction::Click, cx)
        })
        .expect("open");
    cx.run_until_parked();
    assert_eq!(
        url_of(&browser, &tab),
        Some("https://home.example/".to_owned())
    );
}

#[gpui::test]
fn on_the_left_a_split_pane_draws_its_close_button_on_its_icon_and_keeps_option_and_command(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("close-side-panes");
    let (browser, first) = split_on_the_left(cx);
    let shape = crate::sidebar::tab_row::split_pane_shape();
    let icon = bounds(&browser, cx, selector("split-pane-icon", &first));
    let title = bounds(&browser, cx, selector("split-pane-title", &first));
    let pane = bounds(&browser, cx, selector("split-pane", &first));
    hover(&browser, cx, pane.center());
    let close = bounds(&browser, cx, selector("split-pane-close", &first));
    assert_eq!(
        close.center(),
        icon.center(),
        "the close button sits on the icon"
    );
    assert_eq!(close.size.width, px(shape.close_box));
    assert_eq!(
        bounds(&browser, cx, selector("split-pane-title", &first)),
        title,
        "the pane's title keeps its room"
    );
    let _ = take_tab_presses();
    press(&browser, cx, close.center(), Modifiers::command());
    assert!(browser.state().split_of(first.as_str()).is_some());
    assert!(
        selected(&browser).contains(&first),
        "command selects the pane's tab"
    );
    press(&browser, cx, close.center(), Modifiers::alt());
    assert!(browser.state().tab(first.as_str()).is_some());
    assert!(
        browser.state().split_of(first.as_str()).is_none(),
        "option still pulls the pane out"
    );
    assert_eq!(counted("close_button_left"), 0);
    drop(sharing);
}

fn top_strip_on_the_left(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    close_on_left(&browser, cx);
    browser
}

#[gpui::test]
fn on_the_left_a_hovered_strip_tab_draws_its_close_button_on_its_icon_and_keeps_its_title(
    cx: &mut TestAppContext,
) {
    let browser = top_strip_on_the_left(cx);
    let tab = browser.new_tab(
        cx,
        "https://example.org/a-page-with-a-title-long-enough-to-clip",
    );
    let other = browser.new_tab(cx, "https://example.net/");
    browser.settle_strip(cx);
    for shown in [tab, other] {
        let chip = bounds(&browser, cx, selector("strip-tab", &shown));
        let title = bounds(&browser, cx, selector("strip-title", &shown));
        let icon = bounds(&browser, cx, selector("strip-icon", &shown));
        hover(&browser, cx, chip.center());
        let close = bounds(&browser, cx, selector("strip-close", &shown));
        assert_eq!(
            close.size.width,
            px(crate::sidebar::strip_layout::CLOSE_BOX)
        );
        assert_eq!(
            close.center(),
            icon.center(),
            "the close button sits on the icon"
        );
        assert_eq!(
            bounds(&browser, cx, selector("strip-title", &shown)),
            title,
            "the title keeps its room"
        );
        hover(&browser, cx, Point::new(px(1.), px(400.)));
        assert!(
            browser
                .bounds(cx, selector("strip-close", &shown))
                .is_none()
        );
    }
}

#[gpui::test]
fn on_the_left_a_strip_close_command_press_selects_as_on_the_tab_and_a_plain_press_closes(
    cx: &mut TestAppContext,
) {
    let browser = top_strip_on_the_left(cx);
    let first = browser.new_tab(cx, "https://example.org/first");
    let second = browser.new_tab(cx, "https://example.net/second");
    browser.settle_strip(cx);
    let chip = bounds(&browser, cx, selector("strip-tab", &first));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &first)).center();
    press(&browser, cx, at, Modifiers::command());
    assert!(
        browser.state().tab(first.as_str()).is_some(),
        "a command press on the close button closes nothing"
    );
    assert_eq!(
        (browser.active(), selected(&browser)),
        (second.clone(), vec![second.clone(), first]),
        "it adds the tab to the selection, as a command press on the tab does"
    );
    let chip = bounds(&browser, cx, selector("strip-tab", &second));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &second)).center();
    press(&browser, cx, at, Modifiers::none());
    assert!(
        browser.state().tab(second.as_str()).is_none(),
        "a plain press closes"
    );
}

#[gpui::test]
fn on_the_left_renaming_a_hovered_strip_tab_shows_no_close_button(cx: &mut TestAppContext) {
    let browser = top_strip_on_the_left(cx);
    let tab = browser.new_tab(cx, "https://example.org/first");
    browser.new_tab(cx, "https://example.net/second");
    browser.settle_strip(cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(
                crate::msg::Msg::Rename(Some(crate::msg::RenameTarget::Tab(tab.clone()))),
                window,
                cx,
            )
        })
        .expect("open");
    cx.run_until_parked();
    let chip = bounds(&browser, cx, selector("strip-tab", &tab));
    hover(&browser, cx, chip.center());
    assert!(
        browser.bounds(cx, selector("strip-close", &tab)).is_none(),
        "renaming keeps the left close button away"
    );
}

#[gpui::test]
fn on_the_left_a_simulated_control_press_on_a_strip_close_button_closes_as_on_the_right(
    cx: &mut TestAppContext,
) {
    let browser = top_strip_on_the_left(cx);
    let first = browser.new_tab(cx, "https://example.org/first");
    browser.new_tab(cx, "https://example.net/second");
    browser.settle_strip(cx);
    let chip = bounds(&browser, cx, selector("strip-tab", &first));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &first)).center();
    press(&browser, cx, at, Modifiers::control());
    assert!(
        browser.state().tab(first.as_str()).is_none(),
        "the strip treats Control as a plain press, so its close button closes"
    );
}

fn split_on_the_left(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    close_on_left(&browser, cx);
    let first = browser.new_tab(cx, "https://first.example/");
    let second = browser.new_tab(cx, "https://second.example/");
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first.clone(), second],
            orientation: Orientation::Horizontal,
        },
    );
    browser.settle_rows(cx);
    (browser, first)
}

#[gpui::test]
fn on_the_left_option_shift_or_option_let_go_early_still_pulls_a_pane_out(cx: &mut TestAppContext) {
    let sharing = sharing_on("close-side-pane-option");
    let (browser, first) = split_on_the_left(cx);
    let _ = take_tab_presses();
    let pane = bounds(&browser, cx, selector("split-pane", &first));
    hover(&browser, cx, pane.center());
    let at = bounds(&browser, cx, selector("split-pane-close", &first)).center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::alt());
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert!(
        browser.state().tab(first.as_str()).is_some(),
        "letting go of option before the button still pulls the pane out"
    );
    assert!(browser.state().split_of(first.as_str()).is_none());
    let (browser, first) = split_on_the_left(cx);
    let pane = bounds(&browser, cx, selector("split-pane", &first));
    hover(&browser, cx, pane.center());
    let at = bounds(&browser, cx, selector("split-pane-close", &first)).center();
    let both = Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::default()
    };
    press(&browser, cx, at, both);
    assert!(browser.state().tab(first.as_str()).is_some());
    assert!(
        browser.state().split_of(first.as_str()).is_none(),
        "option with shift pulls the pane out, as option alone does"
    );
    let (browser, first) = split_on_the_left(cx);
    let pane = bounds(&browser, cx, selector("split-pane", &first));
    hover(&browser, cx, pane.center());
    let at = bounds(&browser, cx, selector("split-pane-close", &first)).center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::alt());
    visual.run_until_parked();
    assert!(
        browser.state().tab(first.as_str()).is_some(),
        "option added before the button comes up pulls the pane out, as on the right"
    );
    assert!(browser.state().split_of(first.as_str()).is_none());
    assert_eq!(counted("close_button_left"), 0, "a pull-out isn't a close");
    drop(sharing);
}

#[gpui::test]
fn on_the_left_a_row_being_renamed_shows_no_close_or_back_button(cx: &mut TestAppContext) {
    let (browser, tab) = away_pin_on_the_left(cx);
    let at = tab_row(&browser, cx, &tab).center();
    hover(&browser, cx, at);
    assert!(browser.bounds(cx, "row-close").is_some());
    assert!(browser.bounds(cx, "row-reset").is_some());
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(
                crate::msg::Msg::Rename(Some(crate::msg::RenameTarget::Tab(tab.clone()))),
                window,
                cx,
            )
        })
        .expect("open");
    cx.run_until_parked();
    hover(&browser, cx, at);
    assert!(
        browser.bounds(cx, "rename-input").is_some(),
        "the row is being renamed"
    );
    assert!(browser.bounds(cx, "row-close").is_none());
    assert!(browser.bounds(cx, "row-reset").is_none());
    assert!(
        reset_buttons(&browser, cx).is_empty(),
        "assistive technology isn't offered it while renaming"
    );
}

#[gpui::test]
fn on_the_left_a_strip_close_press_counts_and_a_command_press_does_not(cx: &mut TestAppContext) {
    let sharing = sharing_on("close-side-strip");
    let browser = top_strip_on_the_left(cx);
    let first = browser.new_tab(cx, "https://example.org/first");
    let second = browser.new_tab(cx, "https://example.net/second");
    browser.settle_strip(cx);
    let _ = take_tab_presses();
    let chip = bounds(&browser, cx, selector("strip-tab", &first));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &first)).center();
    press(&browser, cx, at, Modifiers::command());
    assert!(browser.state().tab(first.as_str()).is_some());
    assert!(selected(&browser).contains(&first), "command selects it");
    assert_eq!(counted("close_button_left"), 0, "selecting isn't a close");
    let chip = bounds(&browser, cx, selector("strip-tab", &second));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &second)).center();
    press(&browser, cx, at, Modifiers::none());
    assert!(browser.state().tab(second.as_str()).is_none());
    assert_eq!(counted("close_button_left"), 1);
    drop(sharing);
}

#[gpui::test]
fn on_the_left_hide_in_group_keeps_the_tab_and_counts_nothing(cx: &mut TestAppContext) {
    let sharing = sharing_on("close-side-tuck");
    let browser = top_strip_on_the_left(cx);
    let outside = browser.new_tab(cx, "https://outside.example/");
    let member = browser.new_tab(cx, "https://member.example/");
    let other = browser.new_tab(cx, "https://other.example/");
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: vec![member.clone(), other],
            name: "Folder".into(),
            pinned: false,
        },
    );
    let group = browser
        .state()
        .groups
        .values()
        .find(|g| g.name == "Folder")
        .map(|g| g.id.clone())
        .expect("grouped");
    browser.act(
        cx,
        Action::UpdateGroup {
            group,
            patch: GroupPatch {
                collapsed: Some(true),
                ..GroupPatch::default()
            },
        },
    );
    browser.act(
        cx,
        Action::ActivateTab {
            tab: member.clone(),
        },
    );
    browser.settle_strip(cx);
    let _ = take_tab_presses();
    let chip = bounds(&browser, cx, selector("strip-tab", &member));
    hover(&browser, cx, chip.center());
    let at = bounds(&browser, cx, selector("strip-close", &member)).center();
    press(&browser, cx, at, Modifiers::none());
    assert!(
        browser.state().tab(member.as_str()).is_some(),
        "Hide in Group keeps the tab"
    );
    assert_eq!(
        browser.active(),
        outside,
        "it shows the tab outside the group"
    );
    assert_eq!(
        counted("close_button_left"),
        0,
        "Hide in Group isn't a close"
    );
    drop(sharing);
}
