#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px,
};

use super::support::Browser;
use super::usage_sharing::sharing_on;
use crate::sidebar::tab_switcher;

fn setting(browser: &Browser, cx: &mut TestAppContext, key: &str, value: &str) {
    browser.act(
        cx,
        ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set(key, value),
            from_sync: false,
        },
    );
}

fn tabs(browser: &Browser, cx: &mut TestAppContext, count: usize) -> Vec<ardia_state::TabId> {
    setting(browser, cx, "tabSwitcherOrder", "inOrder");
    setting(browser, cx, "tabSwitcherView", "thumbnails");
    (0..count)
        .map(|i| browser.new_tab(cx, &format!("https://site{i}.example/")))
        .collect()
}

fn show(browser: &Browser, cx: &mut TestAppContext) {
    browser.keys(cx, "ctrl-tab");
    std::thread::sleep(tab_switcher::SHOW_AFTER + Duration::from_millis(20));
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "tab-switcher").is_some(),
        "the switcher shows"
    );
}

fn open_now(browser: &Browser) -> Option<tab_switcher::Switcher> {
    tab_switcher::peek(browser.window.as_str())
}

fn step_from_snapshot(browser: &Browser) -> tab_switcher::Step {
    tab_switcher::step(
        &browser.state(),
        browser.window.as_str(),
        false,
        Instant::now(),
    )
}

fn start_switching(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::command("tabSwitcher:forward"), window, cx)
        })
        .expect("open");
    cx.run_until_parked();
}

fn picture() -> Arc<gpui::RenderImage> {
    Arc::new(gpui::RenderImage::new([image::Frame::new(
        image::RgbaImage::new(4, 3),
    )]))
}

#[gpui::test]
fn the_switcher_ignores_empty_cards_hidden_by_the_command_bar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.active();
    setting(&browser, cx, "tabSwitcherOrder", "recent");
    setting(&browser, cx, "tabSwitcherView", "thumbnails");
    setting(&browser, cx, "newTabOpens", "commandBar");
    let empty = browser.new_tab(cx, "");
    browser.act(cx, ardia_state::Action::ActivateTab { tab: first.clone() });
    assert!(
        browser
            .state()
            .hidden_empty_card(&browser.state().tabs[&empty])
    );

    for pin in [None, Some(ardia_state::model::TabPin::Row)] {
        browser.act(
            cx,
            ardia_state::Action::SetPin {
                tab: first.clone(),
                pin,
            },
        );
        assert!(matches!(
            step_from_snapshot(&browser),
            tab_switcher::Step::Nothing
        ));
        assert_eq!(browser.active(), first);
    }

    let plain = browser.new_tab(cx, "https://second.example/");
    assert!(matches!(
        step_from_snapshot(&browser),
        tab_switcher::Step::Opened
    ));
    assert_eq!(
        open_now(&browser).unwrap().ids,
        [plain.clone(), first.clone()]
    );
    tab_switcher::cancel(browser.window.as_str());

    browser.act(
        cx,
        ardia_state::Action::CloseTabs {
            tabs: vec![first.clone()],
            last_closes_window: false,
        },
    );
    assert!(browser.state().tabs[&first].page.is_asleep());
    assert!(matches!(
        step_from_snapshot(&browser),
        tab_switcher::Step::Nothing
    ));
    assert_eq!(browser.active(), plain);
}

#[gpui::test]
fn a_visible_new_tab_page_remains_a_switcher_candidate(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.active();
    setting(&browser, cx, "tabSwitcherOrder", "recent");
    setting(&browser, cx, "tabSwitcherView", "thumbnails");
    setting(&browser, cx, "newTabOpens", "page");
    let new_tab = browser.new_tab(cx, "");
    browser.act(cx, ardia_state::Action::ActivateTab { tab: first.clone() });
    assert!(matches!(
        step_from_snapshot(&browser),
        tab_switcher::Step::Opened
    ));
    assert_eq!(open_now(&browser).unwrap().ids, [first, new_tab]);
    tab_switcher::cancel(browser.window.as_str());
}

#[gpui::test]
fn nightly3_one_destination_waits_for_control_up_without_showing_a_panel(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.active();
    setting(&browser, cx, "newTabOpens", "commandBar");
    let empty = browser.new_tab(cx, "");
    setting(&browser, cx, "tabSwitcherOrder", "recent");
    for view in ["compactList", "none"] {
        browser.act(cx, ardia_state::Action::ActivateTab { tab: empty.clone() });
        setting(&browser, cx, "tabSwitcherView", view);
        start_switching(&browser, cx);
        assert_eq!(browser.active(), empty);
        let pending = open_now(&browser).expect("a pending switch");
        assert!(!pending.visible(pending.opened + tab_switcher::SHOW_AFTER));
        browser.redraw(cx);
        browser.keys(cx, "escape");
        assert!(!tab_switcher::is_open(browser.window.as_str()));
        assert_eq!(browser.active(), empty);

        start_switching(&browser, cx);
        let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_modifiers_change(gpui::Modifiers::none());
        visual.run_until_parked();
        assert_eq!(browser.active(), first);
    }
}

#[gpui::test]
fn nightly3_hidden_and_holderless_pages_are_left_out_of_both_switcher_orders(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let first = browser.active();
    let unloaded = browser.new_tab(cx, "https://unloaded.example/");
    let item = browser.new_tab(cx, "https://item.example/");
    browser.act(
        cx,
        ardia_state::Action::SetTabLiveItem {
            tab: item,
            live_item: Some(ardia_state::model::LiveItem {
                folder_id: "lf".into(),
                item_id: "1".into(),
                completed: false,
            }),
            home: None,
        },
    );
    browser.act(cx, ardia_state::Action::ActivateTab { tab: first.clone() });
    browser.act(
        cx,
        ardia_state::Action::ForgetPages {
            tabs: vec![unloaded],
        },
    );
    for order in ["recent", "inOrder"] {
        setting(&browser, cx, "tabSwitcherOrder", order);
        assert!(matches!(
            step_from_snapshot(&browser),
            tab_switcher::Step::Nothing
        ));
        assert_eq!(browser.active(), first);
    }
}

fn wheel(browser: &Browser, cx: &mut TestAppContext, dx: f32, dy: f32) {
    let panel = browser
        .bounds(cx, "tab-switcher")
        .expect("the switcher shows");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(ScrollEvent {
        position: panel.center(),
        delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..ScrollEvent::default()
    });
    visual.run_until_parked();
    browser.redraw(cx);
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn the_wheel_scrolls_an_overflowing_row_and_counts_once(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-wheel");
    let browser = Browser::open(cx);
    tabs(&browser, cx, 14);
    show(&browser, cx);
    let before = open_now(&browser).expect("open").offset;
    let _ = sharing.taken();
    wheel(&browser, cx, -120.0, 0.0);
    let after = open_now(&browser).expect("open").offset;
    assert!(after > before, "{before} -> {after}");
    wheel(&browser, cx, 0.0, -80.0);
    let further = open_now(&browser).expect("open").offset;
    assert!(
        further > after,
        "a plain mouse wheel moves the row too: {after} -> {further}"
    );
    assert_eq!(sharing.take_one("tab_switcher_wheel_scrolls"), 1);
    browser.redraw(cx);
    assert_eq!(
        open_now(&browser).expect("open").offset,
        further,
        "a redraw keeps the wheel's place"
    );
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn a_switcher_that_fits_does_not_scroll(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-wheel-fits");
    let browser = Browser::open(cx);
    tabs(&browser, cx, 2);
    show(&browser, cx);
    let _ = sharing.taken();
    wheel(&browser, cx, -120.0, 0.0);
    assert_eq!(open_now(&browser).expect("open").offset, 0.0);
    assert_eq!(sharing.take_one("tab_switcher_wheel_scrolls"), 0);
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn the_close_key_closes_the_focused_row_not_the_active_tab(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-close-row");
    let browser = Browser::open(cx);
    tabs(&browser, cx, 3);
    let active = browser.active();
    show(&browser, cx);
    let focused = {
        let open = open_now(&browser).expect("open");
        open.ids[open.index].clone()
    };
    assert_ne!(focused, active);
    let count = browser.tab_count();
    let _ = sharing.taken();
    browser.keys(cx, "cmd-w");
    browser.redraw(cx);
    assert_eq!(browser.tab_count(), count - 1);
    assert!(
        browser.state().tab(focused.as_str()).is_none(),
        "the focused row closed"
    );
    assert_eq!(browser.active(), active, "the active tab stays");
    assert!(
        tab_switcher::is_open(browser.window.as_str()),
        "the switcher stays up"
    );
    assert_eq!(sharing.take_one("tab_switcher_row_closes"), 1);

    browser.keys(cx, "cmd-w");
    assert_eq!(
        browser.tab_count(),
        count - 1,
        "a held key closes no second row"
    );
    tab_switcher::close_key_up(browser.window.as_str());
    browser.keys(cx, "ctrl-w");
    browser.redraw(cx);
    assert_eq!(
        browser.tab_count(),
        count - 2,
        "a fresh press closes the next one"
    );
    assert_eq!(sharing.take_one("tab_switcher_row_closes"), 1);
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn letting_go_of_the_keys_under_a_menu_commits_when_the_menu_closes(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-menu-release");
    let browser = Browser::open(cx);
    tabs(&browser, cx, 2);
    let active = browser.active();
    show(&browser, cx);
    let _ = sharing.taken();
    browser.host.close_menu(false);
    cx.run_until_parked();
    assert!(
        tab_switcher::is_open(browser.window.as_str()),
        "keys still held: it stays"
    );
    browser.host.close_menu(true);
    cx.run_until_parked();
    assert!(!tab_switcher::is_open(browser.window.as_str()));
    assert_ne!(browser.active(), active, "the focused tab was picked");
    assert_eq!(sharing.take_one("tab_switcher_menu_releases"), 1);
}

#[gpui::test]
fn a_switcher_opened_with_no_keys_held_switches_at_once(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-no-keys");
    let browser = Browser::open(cx);
    tabs(&browser, cx, 2);
    let active = browser.active();
    browser.host.close_menu(true);
    cx.run_until_parked();
    let _ = sharing.taken();
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.run_command("tabSwitcher", window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();
    assert!(!tab_switcher::is_open(browser.window.as_str()));
    assert_ne!(browser.active(), active);
    assert_eq!(sharing.take_one("tab_switcher_menu_releases"), 0);
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn cards_show_page_pictures_and_count_ones_that_come_late(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-pictures");
    let browser = Browser::open(cx);
    let opened = tabs(&browser, cx, 3);
    browser.host.set_tab_picture(&opened[0], picture());
    cx.run_until_parked();
    show(&browser, cx);
    assert!(
        browser
            .host
            .remembered_pictures()
            .contains(&browser.active()),
        "opening the switcher takes the current page's picture"
    );
    let _ = sharing.taken();
    browser.redraw(cx);
    assert_eq!(sharing.take_one("tab_switcher_pictures_late"), 0);
    browser.host.set_tab_picture(&opened[1], picture());
    cx.run_until_parked();
    browser.redraw(cx);
    assert_eq!(sharing.take_one("tab_switcher_pictures_late"), 1);
    browser.host.set_tab_picture(&opened[1], picture());
    cx.run_until_parked();
    browser.redraw(cx);
    assert_eq!(
        sharing.take_one("tab_switcher_pictures_late"),
        0,
        "once per card"
    );
}

fn report_sheet(
    browser: &Browser,
    recording: crate::report::state::RecordingState,
) -> Option<crate::report::state::ReportView> {
    Some(crate::report::state::ReportView {
        window: Some(browser.window.clone()),
        recording,
        ..crate::report::state::ReportView::default()
    })
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn opening_report_a_problem_closes_the_switcher(cx: &mut TestAppContext) {
    let sharing = sharing_on("switcher-report-opens");
    let browser = Browser::open(cx);
    for tab in tabs(&browser, cx, 3) {
        browser.host.set_tab_picture(&tab, picture());
    }
    cx.run_until_parked();
    show(&browser, cx);
    let _ = sharing.taken();
    browser.keys(cx, "alt-shift-cmd-i");
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "report-sheet").is_some(),
        "Report a Problem opened"
    );
    assert!(
        !tab_switcher::is_open(browser.window.as_str()),
        "the sheet closes the switcher, so a recording can't start with its cards on screen"
    );
    assert!(browser.bounds(cx, "tab-switcher").is_none());
    assert_eq!(sharing.take_one("tab_switcher_dismissed_by_report"), 1);
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn enter_right_after_report_a_problem_keeps_the_sheet_and_the_tab(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    for tab in tabs(&browser, cx, 3) {
        browser.host.set_tab_picture(&tab, picture());
    }
    cx.run_until_parked();
    show(&browser, cx);
    let active = browser.active();
    cx.update_window(browser.handle.into(), |_, window, cx| {
        for key in ["alt-shift-cmd-i", "enter"] {
            window.dispatch_keystroke(gpui::Keystroke::parse(key).expect("a key"), cx);
        }
    })
    .expect("the window is open");
    cx.run_until_parked();
    browser.redraw(cx);
    assert!(browser.bounds(cx, "report-sheet").is_some());
    assert!(!tab_switcher::is_open(browser.window.as_str()));
    assert_eq!(
        browser.active(),
        active,
        "the frame that shows the sheet closed the switcher before Enter arrived"
    );
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn the_switcher_does_not_open_over_the_report_sheet(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    for tab in tabs(&browser, cx, 3) {
        browser.host.set_tab_picture(&tab, picture());
    }
    let active = browser.active();
    browser.keys(cx, "alt-shift-cmd-i");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "report-sheet").is_some());
    start_switching(&browser, cx);
    browser
        .handle
        .update(cx, |_, window, cx| {
            window.dispatch_action(
                crate::keybindings::mouse_action_for(
                    ardia_state::ctrl_tab_keys::SWITCHER_FORWARD,
                    0,
                ),
                cx,
            )
        })
        .expect("the window is open");
    cx.run_until_parked();
    browser.redraw(cx);
    assert!(
        !tab_switcher::is_open(browser.window.as_str()),
        "a switcher shortcut, a mouse button one included, does nothing while the sheet shows"
    );
    assert!(browser.bounds(cx, "tab-switcher").is_none());
    assert_eq!(browser.active(), active, "and switches nothing");
    browser
        .host
        .show_report(Some(crate::report::state::ReportView {
            window: Some(ardia_state::WindowId::new("another-window")),
            ..crate::report::state::ReportView::default()
        }));
    cx.run_until_parked();
    start_switching(&browser, cx);
    assert!(
        tab_switcher::is_open(browser.window.as_str()),
        "a sheet in another window doesn't stop this one's switcher"
    );
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn a_switcher_held_through_a_recording_closes_when_the_sheet_returns(cx: &mut TestAppContext) {
    use crate::report::state::RecordingState;
    let browser = Browser::open(cx);
    for tab in tabs(&browser, cx, 3) {
        browser.host.set_tab_picture(&tab, picture());
    }
    browser.host.show_report(report_sheet(
        &browser,
        RecordingState::Recording {
            seconds: 59.0,
            include_pages: false,
        },
    ));
    cx.run_until_parked();
    show(&browser, cx);
    browser.host.show_report(report_sheet(
        &browser,
        RecordingState::Saving {
            include_pages: false,
        },
    ));
    cx.run_until_parked();
    assert!(
        !tab_switcher::is_open(browser.window.as_str()),
        "the hub's change alone redraws the window and closes the switcher"
    );
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "report-sheet").is_some(),
        "the sheet comes back when the recording stops"
    );
    assert!(
        !tab_switcher::is_open(browser.window.as_str()),
        "so Record again can't start a recording with the switcher's cards on screen"
    );
    assert!(browser.bounds(cx, "tab-switcher").is_none());
}

#[gpui::test]
fn a_tab_kept_in_front_for_a_moment_gets_its_picture_taken(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://settled.example/");
    browser.redraw(cx);
    assert!(!browser.host.remembered_pictures().contains(&tab));
    cx.executor()
        .advance_clock(tab_switcher::PICTURE_SETTLE + Duration::from_millis(50));
    cx.run_until_parked();
    assert!(browser.host.remembered_pictures().contains(&tab));
}

#[gpui::test]
#[cfg(target_os = "macos")]
fn the_arrow_keys_move_the_focus_like_the_old_switcher(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    tabs(&browser, cx, 3);
    show(&browser, cx);
    let start = open_now(&browser).expect("open").index;
    let count = open_now(&browser).expect("open").ids.len();
    browser.keys(cx, "right");
    assert_eq!(open_now(&browser).expect("open").index, (start + 1) % count);
    browser.keys(cx, "left");
    browser.keys(cx, "left");
    assert_eq!(
        open_now(&browser).expect("open").index,
        (start + count - 1) % count
    );
    assert!(
        tab_switcher::is_open(browser.window.as_str()),
        "arrows don't commit"
    );
}

fn loading(browser: &Browser, cx: &mut TestAppContext, tab: &ardia_state::TabId, on: bool) {
    browser.act(
        cx,
        ardia_state::Action::UpdatePage {
            tab: tab.clone(),
            update: ardia_state::actions::PageUpdate {
                loading: Some(on),
                ..Default::default()
            },
        },
    );
    browser.redraw(cx);
}

#[gpui::test]
fn a_loading_page_gets_its_picture_once_it_has_loaded(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://slow.example/");
    loading(&browser, cx, &tab, true);
    cx.executor()
        .advance_clock(tab_switcher::PICTURE_SETTLE + Duration::from_millis(50));
    cx.run_until_parked();
    assert!(
        !browser.host.remembered_pictures().contains(&tab),
        "no picture while it loads"
    );
    loading(&browser, cx, &tab, false);
    cx.executor()
        .advance_clock(tab_switcher::PICTURE_SETTLE + Duration::from_millis(50));
    cx.run_until_parked();
    assert!(browser.host.remembered_pictures().contains(&tab));
}
