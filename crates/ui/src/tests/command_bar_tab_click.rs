use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use state::model::{Orientation, TabPin, TileFolder};
use state::settings::SettingsPatch;
use state::windows::Popover;
use state::{Action, TabId};

use super::motion_check::with_view;
use super::support::{
    Browser, activate, advance_frames as frames, bounds as selector_bounds,
    outlast_page_focus_wait, page_holds_focus, popover, send_and_park as send,
};
use super::usage_sharing::sharing_on;
use crate::msg::Msg;

static NEXT_NATIVE_VIEW: AtomicUsize = AtomicUsize::new(0x9000);

fn attach_page(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    let raw = NEXT_NATIVE_VIEW.fetch_add(0x10, Ordering::Relaxed);
    browser.host.set_native_views(
        tab.clone(),
        Some(engine::NativeViewHandle(raw as *mut std::ffi::c_void)),
        None,
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
}

fn bar_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.view(cx, |view| view.panel().is_open())
}

fn open_window(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    activate(cx, browser.handle.into());
    browser
}

fn snap_layout(browser: &Browser, cx: &mut TestAppContext) {
    browser.redraw(cx);
    with_view(browser, cx, |view, _, _| view.snap_dock(view.dock.target()));
    browser.redraw(cx);
    browser.settle_rows(cx);
}

fn click_in_window(browser: &Browser, cx: &mut TestAppContext, selector: &str) {
    browser.redraw(cx);
    let at = {
        let mut visual = browser.visual(cx);
        selector_bounds(&mut visual, selector).center()
    };
    browser.click_at(cx, at);
}

#[gpui::test]
fn clicking_another_tab_in_top_strip_switches_and_closes_command_bar(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    browser.patch(cx, SettingsPatch::new().set("tabLayout", "top"));
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    let pinned = browser.new_tab(cx, "https://pinned.example/");
    let split_left = browser.new_tab(cx, "https://left.example/");
    let split_right = browser.new_tab(cx, "https://right.example/");
    browser.set_pin(cx, &pinned, Some(TabPin::TILE));
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![split_left.clone(), split_right.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    for tab in [&first, &second, &pinned, &split_left, &split_right] {
        attach_page(&browser, cx, tab);
    }
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    for placement in ["field", "centred"] {
        browser.patch(
            cx,
            SettingsPatch::new().set("commandBarPlacement", placement),
        );
        browser.activate_tab(cx, &first);
        snap_layout(&browser, cx);

        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{placement}: cmd-l opens bar");
        browser.keys(cx, "cmd-c");
        browser.redraw(cx);

        let before_asks = browser.host.page_focus_asks().len();
        click_in_window(&browser, cx, &format!("strip-tab:{second}"));
        frames(&browser, cx, 4);

        assert_eq!(
            browser.active(),
            second,
            "{placement}: one click switches to the clicked top-strip tab"
        );
        assert!(
            !bar_open(&browser, cx),
            "{placement}: switching tabs dismisses the address bar"
        );
        assert!(
            page_holds_focus(&browser, cx, &second),
            "{placement}: keyboard focus moves to the switched tab's page"
        );
        let asks: Vec<TabId> = browser
            .host
            .page_focus_asks()
            .into_iter()
            .skip(before_asks)
            .collect();
        assert!(
            !asks.contains(&first),
            "{placement}: old tab should not receive a spurious focus ask: {asks:?}"
        );
    }

    for (selector, target, label) in [
        (format!("strip-pin:{pinned}"), pinned.clone(), "strip pin"),
        (
            format!("strip-split-title:{split_right}"),
            split_right.clone(),
            "strip split part",
        ),
    ] {
        browser.activate_tab(cx, &first);
        snap_layout(&browser, cx);
        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{label}: cmd-l opens bar");
        click_in_window(&browser, cx, &selector);
        frames(&browser, cx, 4);
        assert_eq!(browser.active(), target, "{label}: one click switches tab");
        assert!(!bar_open(&browser, cx), "{label}: bar closes");
        assert!(
            page_holds_focus(&browser, cx, &target),
            "{label}: focus moves to switched tab"
        );
    }
}

#[gpui::test]
fn clicking_another_tab_in_sidebar_switches_and_closes_command_bar(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    browser.patch(cx, SettingsPatch::new().set("tabLayout", "sidebar"));
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    let pinned = browser.new_tab(cx, "https://pinned.example/");
    let split_left = browser.new_tab(cx, "https://left.example/");
    let split_right = browser.new_tab(cx, "https://right.example/");
    browser.set_pin(cx, &pinned, Some(TabPin::TILE));
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![split_left.clone(), split_right.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    for tab in [&first, &second, &pinned, &split_left, &split_right] {
        attach_page(&browser, cx, tab);
    }
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    let targets = [
        (format!("tab-row:{second}"), second.clone(), "sidebar row"),
        (format!("tile:{pinned}"), pinned.clone(), "pinned tile"),
        (
            format!("split-pane:{split_right}"),
            split_right.clone(),
            "sidebar split pane",
        ),
    ];
    for (selector, target, label) in targets {
        browser.activate_tab(cx, &first);
        snap_layout(&browser, cx);

        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{label}: cmd-l opens bar");
        click_in_window(&browser, cx, &selector);
        frames(&browser, cx, 4);

        assert_eq!(browser.active(), target, "{label}: one click switches tab");
        assert!(
            !bar_open(&browser, cx),
            "{label}: address bar closes on switch"
        );
        assert!(
            page_holds_focus(&browser, cx, &target),
            "{label}: keyboard focus moves to switched tab"
        );
    }
}

#[gpui::test]
fn clicking_the_active_tab_closes_the_command_bar_and_refocuses_the_page(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    let first = browser.new_tab(cx, "https://one.example/");
    let _second = browser.new_tab(cx, "https://two.example/");
    attach_page(&browser, cx, &first);
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);

    for (layout, selector) in [
        ("top", format!("strip-tab:{first}")),
        ("sidebar", format!("tab-row:{first}")),
    ] {
        browser.patch(cx, SettingsPatch::new().set("tabLayout", layout));
        snap_layout(&browser, cx);

        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{layout}: cmd-l opens bar");
        click_in_window(&browser, cx, &selector);
        frames(&browser, cx, 4);

        assert_eq!(browser.active(), first, "{layout}: stays on active tab");
        assert!(
            !bar_open(&browser, cx),
            "{layout}: clicking active tab dismisses address bar"
        );
        assert!(
            page_holds_focus(&browser, cx, &first),
            "{layout}: clicking active tab returns keyboard focus to page"
        );
    }
}

#[gpui::test]
fn outside_clicks_and_occluding_overlays_keep_command_bar_dismissal_intact(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("command-bar-tab-click-outside");
    let browser = open_window(cx);
    browser.patch(cx, SettingsPatch::new().set("tabLayout", "top"));
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    attach_page(&browser, cx, &first);
    attach_page(&browser, cx, &second);
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    let _ = sharing.taken();
    let size = browser.update(cx, |_, window, _| window.viewport_size());
    browser.click_at(cx, point(size.width - px(12.), size.height - px(12.)));
    assert!(!bar_open(&browser, cx), "page click closes address bar");
    assert_eq!(browser.active(), first, "page click does not switch tabs");
    assert_eq!(sharing.take_one("command_bar_outside_press_closes"), 1);

    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    let _ = sharing.taken();
    let strip = browser
        .view(cx, |view| view.chrome_layout().and_then(|l| l.strip))
        .expect("top strip layout");
    browser.click_at(
        cx,
        point(px(strip.right() - 24.0), px(strip.y + strip.h / 2.0)),
    );
    assert!(
        !bar_open(&browser, cx),
        "clicking empty space in the tab strip closes the address bar"
    );
    assert_eq!(
        browser.active(),
        first,
        "empty strip click does not switch tabs"
    );
    assert_eq!(sharing.take_one("command_bar_outside_press_closes"), 1);

    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    let panel_center = browser.drawn(cx, "command-panel").center();
    browser.click_at(cx, panel_center);
    assert!(
        bar_open(&browser, cx),
        "clicking inside the command bar keeps it open"
    );
    assert_eq!(browser.active(), first);

    let second_center = {
        let mut visual = browser.visual(cx);
        selector_bounds(&mut visual, &format!("strip-tab:{second}")).center()
    };
    {
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_down(second_center, MouseButton::Right, gpui::Modifiers::none());
        visual.simulate_mouse_up(second_center, MouseButton::Right, gpui::Modifiers::none());
        visual.run_until_parked();
    }
    assert!(
        !bar_open(&browser, cx),
        "right-clicking a tab closes the address bar"
    );
    assert_eq!(
        browser.active(),
        first,
        "right-clicking a tab does not switch tabs"
    );
    assert!(
        browser.view(cx, |view| view.ui().menu.is_none()),
        "right-clicking a tab while bar is open does not open a context menu"
    );

    send(&browser, cx, Msg::TogglePopover(Popover::SiteControls));
    assert_eq!(popover(&browser), Some(Popover::SiteControls));
    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    click_in_window(&browser, cx, &format!("strip-tab:{second}"));
    assert!(
        !bar_open(&browser, cx),
        "click over occluding popover closes command bar first"
    );
    assert_eq!(
        popover(&browser),
        Some(Popover::SiteControls),
        "occluding popover remains until next click"
    );
    assert_eq!(
        browser.active(),
        first,
        "click does not switch tabs behind an occluding popover"
    );
}

#[gpui::test]
fn clicking_inside_command_bar_overlapping_sidebar_tabs_does_not_switch_tabs(
    cx: &mut TestAppContext,
) {
    let browser = open_window(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("tabLayout", "sidebar")
            .set("addressBar", "sidebar")
            .set("commandBarPlacement", "field"),
    );
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    let third = browser.new_tab(cx, "https://three.example/");
    for tab in [&first, &second, &third] {
        attach_page(&browser, cx, tab);
    }
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    browser.keys(cx, "cmd-l");
    browser.redraw(cx);
    assert!(bar_open(&browser, cx));

    let panel = browser.drawn(cx, "command-panel");
    let covered_tab = [&second, &third].into_iter().find_map(|tab| {
        let mut visual = browser.visual(cx);
        let row = selector_bounds(&mut visual, &format!("tab-row:{tab}"));
        let overlap = panel.intersect(&row);
        (!overlap.is_empty()).then_some(overlap.center())
    });
    let at = covered_tab.unwrap_or_else(|| panel.center());
    browser.click_at(cx, at);

    assert!(
        bar_open(&browser, cx),
        "clicking inside the overlapping command panel keeps it open"
    );
    assert_eq!(
        browser.active(),
        first,
        "clicking inside the command panel never clicks through to a covered tab"
    );
}

#[gpui::test]
fn top_strip_modes_minimalism_and_split_exits_switch_in_one_click(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    let outside = browser.new_tab(cx, "https://outside.example/");
    let split_left = browser.new_tab(cx, "https://left.example/");
    let split_right = browser.new_tab(cx, "https://right.example/");
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![split_left.clone(), split_right.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    for tab in [&outside, &split_left, &split_right] {
        attach_page(&browser, cx, tab);
    }
    outlast_page_focus_wait(cx);

    for (mode, minimal) in [("simple", false), ("genius", false), ("simple", true)] {
        browser.patch(
            cx,
            SettingsPatch::new()
                .set("tabLayout", "top")
                .set("stripMode", mode)
                .set("minimalismMode", minimal),
        );

        browser.activate_tab(cx, &split_left);
        snap_layout(&browser, cx);
        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{mode}/{minimal}: bar opens");
        click_in_window(&browser, cx, &format!("strip-split-title:{split_right}"));
        frames(&browser, cx, 4);
        assert_eq!(
            browser.active(),
            split_right,
            "{mode}/{minimal}: switches to sibling pane inside split"
        );
        assert!(!bar_open(&browser, cx));
        assert!(page_holds_focus(&browser, cx, &split_right));

        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx));
        click_in_window(&browser, cx, &format!("strip-tab:{outside}"));
        frames(&browser, cx, 4);
        assert_eq!(
            browser.active(),
            outside,
            "{mode}/{minimal}: leaving a split (defer_pick) switches in one click"
        );
        assert!(!bar_open(&browser, cx));
        assert!(page_holds_focus(&browser, cx, &outside));
    }
}

#[gpui::test]
fn sidebar_right_side_pinned_row_group_and_split_exit_switch_in_one_click(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("tabLayout", "sidebar")
            .set("sidebarSide", "right")
            .set("addressBar", "toolbar"),
    );
    let first = browser.new_tab(cx, "https://one.example/");
    let pinned_row = browser.new_tab(cx, "https://pinned-row.example/");
    let grouped = browser.new_tab(cx, "https://grouped.example/");
    let split_left = browser.new_tab(cx, "https://left.example/");
    let split_right = browser.new_tab(cx, "https://right.example/");
    browser.set_pin(cx, &pinned_row, Some(TabPin::Row));
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: vec![grouped.clone()],
            name: "Docs".into(),
            pinned: false,
        },
    );
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![split_left.clone(), split_right.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    for tab in [&first, &pinned_row, &grouped, &split_left, &split_right] {
        attach_page(&browser, cx, tab);
    }
    outlast_page_focus_wait(cx);

    for (start, selector, expected, label) in [
        (
            &first,
            format!("tab-row:{pinned_row}"),
            pinned_row.clone(),
            "pinned row",
        ),
        (
            &first,
            format!("tab-row:{grouped}"),
            grouped.clone(),
            "grouped tab",
        ),
        (
            &split_left,
            format!("tab-row:{first}"),
            first.clone(),
            "leaving sidebar split (defer_pick)",
        ),
        (
            &split_left,
            format!("split-pane:{split_right}"),
            split_right.clone(),
            "sibling sidebar split pane",
        ),
    ] {
        browser.activate_tab(cx, start);
        snap_layout(&browser, cx);
        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx), "{label}: cmd-l opens bar");
        click_in_window(&browser, cx, &selector);
        frames(&browser, cx, 4);
        assert_eq!(browser.active(), expected, "{label}: switches in one click");
        assert!(!bar_open(&browser, cx), "{label}: closes bar");
        assert!(
            page_holds_focus(&browser, cx, &expected),
            "{label}: moves keyboard focus to switched tab"
        );
    }

    let sidebar = browser
        .view(cx, |view| view.chrome_layout().and_then(|l| l.sidebar))
        .expect("right sidebar layout");
    browser.activate_tab(cx, &first);
    snap_layout(&browser, cx);
    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    browser.click_at(
        cx,
        point(px(sidebar.x + sidebar.w / 2.0), px(sidebar.bottom() - 80.0)),
    );
    assert!(
        !bar_open(&browser, cx),
        "empty sidebar space still dismisses the address bar"
    );
    assert_eq!(browser.active(), first);
}

#[gpui::test]
fn new_tab_command_bar_and_muscle_memory_double_click_behave_cleanly(cx: &mut TestAppContext) {
    let browser = open_window(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("tabLayout", "sidebar")
            .set("newTabOpens", "commandBar"),
    );
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    attach_page(&browser, cx, &first);
    attach_page(&browser, cx, &second);
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    let tabs_before = browser.state().tabs.len();
    browser.keys(cx, "cmd-t");
    assert!(bar_open(&browser, cx));
    click_in_window(&browser, cx, &format!("tab-row:{second}"));
    frames(&browser, cx, 4);
    assert_eq!(browser.active(), second);
    assert!(!bar_open(&browser, cx));
    assert_eq!(
        browser.state().tabs.len(),
        tabs_before,
        "switching away from a cmd-t command bar does not create an orphan tab"
    );

    browser.activate_tab(cx, &first);
    snap_layout(&browser, cx);
    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    let target_center = {
        let mut visual = browser.visual(cx);
        selector_bounds(&mut visual, &format!("tab-row:{second}")).center()
    };
    browser.click_at(cx, target_center);
    browser.rapid_click_at(cx, target_center);
    frames(&browser, cx, 4);
    assert_eq!(browser.active(), second);
    assert!(!bar_open(&browser, cx));
    assert!(
        browser.view(cx, |view| view.ui().rename.is_none()),
        "a rapid follow-up click after switching from the command bar must not trigger rename"
    );
}

#[gpui::test]
fn modified_middle_and_folder_clicks_do_not_switch_or_close_tabs_behind_bar(
    cx: &mut TestAppContext,
) {
    let browser = open_window(cx);
    browser.patch(cx, SettingsPatch::new().set("tabLayout", "sidebar"));
    let first = browser.new_tab(cx, "https://one.example/");
    let second = browser.new_tab(cx, "https://two.example/");
    let folder_a = browser.new_tab(cx, "https://fa.example/");
    let folder_b = browser.new_tab(cx, "https://fb.example/");
    let folder = TileFolder {
        id: "folder-1".into(),
        name: "Apps".into(),
        renamed_at: None,
    };
    browser.set_pin(
        cx,
        &folder_a,
        Some(TabPin::Tile {
            folder: Some(folder.clone()),
        }),
    );
    browser.set_pin(
        cx,
        &folder_b,
        Some(TabPin::Tile {
            folder: Some(folder),
        }),
    );
    for tab in [&first, &second, &folder_a, &folder_b] {
        attach_page(&browser, cx, tab);
    }
    browser.activate_tab(cx, &first);
    outlast_page_focus_wait(cx);
    snap_layout(&browser, cx);

    let second_center = {
        let mut visual = browser.visual(cx);
        selector_bounds(&mut visual, &format!("tab-row:{second}")).center()
    };

    for modifiers in [Modifiers::command(), Modifiers::shift(), Modifiers::alt()] {
        browser.keys(cx, "cmd-l");
        assert!(bar_open(&browser, cx));
        {
            let mut visual = browser.visual(cx);
            visual.simulate_click(second_center, modifiers);
            visual.run_until_parked();
        }
        assert!(
            !bar_open(&browser, cx),
            "modified click {modifiers:?} closes address bar"
        );
        assert_eq!(
            browser.active(),
            first,
            "modified click {modifiers:?} does not switch tabs"
        );
        assert!(
            browser
                .state()
                .window(browser.window.as_str())
                .unwrap()
                .chrome
                .selection
                .is_empty(),
            "modified click {modifiers:?} does not mutate tab multi-selection"
        );
    }

    let tabs_before = browser.state().tabs.len();
    browser.keys(cx, "cmd-l");
    assert!(bar_open(&browser, cx));
    {
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_down(second_center, MouseButton::Middle, Modifiers::none());
        visual.simulate_mouse_up(second_center, MouseButton::Middle, Modifiers::none());
        visual.run_until_parked();
    }
    assert_eq!(
        browser.state().tabs.len(),
        tabs_before,
        "middle-clicking a tab behind an open address bar must not close it"
    );
    assert_eq!(browser.active(), first);

    let folder_center = {
        let mut visual = browser.visual(cx);
        selector_bounds(&mut visual, "folder-tile").center()
    };
    browser.click_at(cx, folder_center);
    assert!(
        !bar_open(&browser, cx),
        "clicking a pinned tile folder closes the address bar"
    );
    assert_eq!(
        browser.active(),
        first,
        "clicking a pinned tile folder does not switch tabs"
    );
    assert!(
        browser.bounds(cx, "folder-panel").is_none(),
        "clicking a pinned tile folder behind the address bar does not open the folder popover"
    );
}
