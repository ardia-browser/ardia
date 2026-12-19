use ardia_state::model::TabPin;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use ardia_theme::layout::sidebar;
use gpui::{Pixels, TestAppContext, VisualTestContext, point, px, size};

use super::support::{Browser, tab_selector};
use crate::msg::Msg;
use crate::sidebar::scroll_edge;

const NARROW: f32 = 160.0;
const SHORT: f32 = 220.0;
const TALL: f32 = 1000.0;

fn open_narrow(cx: &mut TestAppContext, height: f32, clear: bool) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    cx.simulate_window_resize(browser.handle.into(), size(px(960.0), px(height)));
    cx.run_until_parked();
    if !clear {
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("showClearButton", serde_json::json!(false)),
                from_sync: false,
            },
        );
    }
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::SidebarWidth(NARROW), window, cx);
            view.handle(Msg::SidebarResized, window, cx);
        })
        .expect("open");
    cx.run_until_parked();
    let first = browser.active();
    (browser, first)
}

fn pin_tiles(browser: &Browser, cx: &mut TestAppContext, count: usize) {
    for i in 0..count {
        let tab = browser.new_tab(cx, &format!("https://tile-{i}.example/app"));
        browser.act(
            cx,
            Action::SetPin {
                tab,
                pin: Some(TabPin::Tile { folder: None }),
            },
        );
    }
}

fn add_tabs(browser: &Browser, cx: &mut TestAppContext, count: usize) {
    for i in 0..count {
        browser.new_tab(cx, &format!("https://tab-{i}.example/page"));
    }
}

fn row_bounds(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> gpui::Bounds<Pixels> {
    browser
        .bounds(cx, tab_selector("tab-row", tab))
        .unwrap_or_else(|| panic!("tab {} is on screen", tab.as_str()))
}

fn grid_bounds(browser: &Browser, cx: &mut TestAppContext) -> gpui::Bounds<Pixels> {
    browser.bounds(cx, "pinned-grid").expect("top apps")
}

fn gap_above(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> f32 {
    browser.settle_rows(cx);
    let grid = grid_bounds(browser, cx);
    let row = row_bounds(browser, cx, tab);
    f32::from(row.origin.y - grid.bottom())
}

fn expect_gap(gap: f32) {
    let want = crate::sidebar::TILES_TO_LIST;
    assert!(
        (gap - want).abs() <= 1.0,
        "the gap under Top Apps is {gap}pt, want a single {want}pt gap"
    );
}

fn expect_grid_rows(height: f32, rows: f32) {
    let tile = sidebar::pinned_tile_height();
    let gap = sidebar::PINNED_TILE_GAP;
    let want = rows * tile + (rows - 1.0) * gap;
    assert!(
        (height - want).abs() <= 1.0,
        "Top Apps are {height}pt tall, {rows} rows would be {want}pt"
    );
}

fn list_can_scroll(browser: &Browser) -> f32 {
    let profile = browser
        .state()
        .window(browser.window.as_str())
        .expect("the window")
        .profile_id
        .clone();
    let handle = scroll_edge::handle(&format!("{}:{profile}", browser.window.as_str()));
    f32::from(handle.max_offset().y)
}

fn scroll_list(browser: &Browser, cx: &mut TestAppContext) {
    let list = browser.bounds(cx, "sidebar-list").expect("the tab list");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-48.0))),
        ..Default::default()
    });
    visual.run_until_parked();
    browser.redraw(cx);
}

fn shift(before: gpui::Bounds<Pixels>, after: gpui::Bounds<Pixels>) -> f32 {
    f32::from(after.origin.y - before.origin.y)
}

#[gpui::test]
fn a_wrapped_scrolling_top_apps_grid_keeps_six_points_above_the_first_tab(cx: &mut TestAppContext) {
    let (browser, first) = open_narrow(cx, SHORT, false);
    pin_tiles(&browser, cx, 3);
    add_tabs(&browser, cx, 12);
    let gap = gap_above(&browser, cx, &first);
    let grid = grid_bounds(&browser, cx);
    expect_grid_rows(f32::from(grid.size.height), 2.0);
    expect_gap(gap);
    assert!(
        list_can_scroll(&browser) > 48.0,
        "the wrapped grid shares the scroller with the tabs"
    );
    let row = row_bounds(&browser, cx, &first);
    scroll_list(&browser, cx);
    let grid_shift = shift(grid, grid_bounds(&browser, cx));
    let row_shift = shift(row, row_bounds(&browser, cx, &first));
    assert!(
        grid_shift < -8.0,
        "Top Apps scroll with the list ({grid_shift}pt), so this is the scrolling grid"
    );
    assert!(
        (grid_shift - row_shift).abs() <= 1.0,
        "the first tab stays {gap}pt under the grid while both scroll (grid {grid_shift}, tab {row_shift})"
    );
}

#[gpui::test]
fn a_docked_single_row_of_top_apps_keeps_its_six_point_gap(cx: &mut TestAppContext) {
    let (browser, first) = open_narrow(cx, TALL, false);
    pin_tiles(&browser, cx, 2);
    add_tabs(&browser, cx, 24);
    let gap = gap_above(&browser, cx, &first);
    let grid = grid_bounds(&browser, cx);
    expect_grid_rows(f32::from(grid.size.height), 1.0);
    expect_gap(gap);
    assert!(
        list_can_scroll(&browser) > 48.0,
        "the tab list overflows under the docked row"
    );
    let row = row_bounds(&browser, cx, &first);
    scroll_list(&browser, cx);
    let grid_shift = shift(grid, grid_bounds(&browser, cx));
    let row_shift = shift(row, row_bounds(&browser, cx, &first));
    assert!(
        grid_shift.abs() <= 1.0,
        "a single docked row stays put while the list scrolls ({grid_shift}pt)"
    );
    assert!(
        row_shift < -8.0,
        "the tab under that row still scrolls ({row_shift}pt) and keeps the {gap}pt gap"
    );
}

#[gpui::test]
fn a_scrolling_top_apps_grid_keeps_one_six_point_gap_above_pinned_rows(cx: &mut TestAppContext) {
    let (browser, first) = open_narrow(cx, SHORT, false);
    pin_tiles(&browser, cx, 3);
    let pinned = browser.new_tab(cx, "https://pinned-row.example/page");
    browser.act(
        cx,
        Action::SetPin {
            tab: pinned.clone(),
            pin: Some(TabPin::Row),
        },
    );
    add_tabs(&browser, cx, 12);
    let gap = gap_above(&browser, cx, &pinned);
    let grid = grid_bounds(&browser, cx);
    expect_grid_rows(f32::from(grid.size.height), 2.0);
    expect_gap(gap);
    let unpinned = row_bounds(&browser, cx, &first);
    let pinned_row = row_bounds(&browser, cx, &pinned);
    assert!(
        pinned_row.origin.y < unpinned.origin.y,
        "the pinned row sits above the first tab"
    );
    assert!(
        list_can_scroll(&browser) > 48.0,
        "the wrapped grid shares the scroller with the pinned row"
    );
    scroll_list(&browser, cx);
    let grid_shift = shift(grid, grid_bounds(&browser, cx));
    let row_shift = shift(pinned_row, row_bounds(&browser, cx, &pinned));
    assert!(
        grid_shift < -8.0,
        "Top Apps scroll with the pinned row ({grid_shift}pt)"
    );
    assert!(
        (grid_shift - row_shift).abs() <= 1.0,
        "pinned rows keep a single {gap}pt gap while scrolling (grid {grid_shift}, row {row_shift})"
    );
}

#[gpui::test]
fn a_scrolling_grid_keeps_the_clear_divider_against_the_tiles(cx: &mut TestAppContext) {
    let (browser, _first) = open_narrow(cx, SHORT, true);
    pin_tiles(&browser, cx, 3);
    add_tabs(&browser, cx, 12);
    browser.settle_rows(cx);
    let grid = grid_bounds(&browser, cx);
    let divider = browser
        .bounds(cx, "clear-divider")
        .expect("the Clear divider");
    expect_grid_rows(f32::from(grid.size.height), 2.0);
    let gap = f32::from(divider.origin.y - grid.bottom());
    assert!(
        gap.abs() <= 1.0,
        "with Clear on, the divider sits on the scrolling grid, measured {gap}pt"
    );
    assert!(
        list_can_scroll(&browser) > 48.0,
        "the wrapped grid shares the scroller with the divider"
    );
    scroll_list(&browser, cx);
    let grid_shift = shift(grid, grid_bounds(&browser, cx));
    let divider_shift = shift(
        divider,
        browser
            .bounds(cx, "clear-divider")
            .expect("the Clear divider"),
    );
    assert!(
        grid_shift < -8.0,
        "Top Apps scroll with the list ({grid_shift}pt)"
    );
    assert!(
        (grid_shift - divider_shift).abs() <= 1.0,
        "the divider stays against the grid while both scroll (grid {grid_shift}, divider {divider_shift})"
    );
}
