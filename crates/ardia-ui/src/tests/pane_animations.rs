use std::time::Duration;

use ardia_state::{Action, GroupId, TabId};
use gpui::{Modifiers, MouseButton, TestAppContext, point, px};

use super::support::{
    Browser, FRAME, InWindow, MacGlass, SteppedClock, outlast_page_focus_wait, rebuilds_per_frame,
};

fn pointer_on_the_page(browser: &Browser, cx: &mut TestAppContext) {
    let page = browser.drawn(cx, "sidebar");
    let away = point(page.right() + px(300.), page.center().y);
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(away, None, Modifiers::none());
    visual.run_until_parked();
}

fn bottom_group(cx: &mut TestAppContext) -> (Browser, Vec<TabId>, GroupId) {
    let browser = Browser::open(cx);
    let tabs: Vec<TabId> = (0..8)
        .map(|i| browser.new_tab(cx, &format!("https://anim{i}.test/page")))
        .collect();
    browser.create_group(cx, tabs[5..8].to_vec(), "Below");
    browser.activate_tab(cx, &tabs[1]);
    browser.redraw(cx);
    browser.settle_rows(cx);
    let group = browser
        .state()
        .group_of(tabs[5].as_str())
        .map(|g| g.id.clone())
        .expect("the group");
    outlast_page_focus_wait(cx);
    rebuilds_per_frame(&browser, cx, 30);
    (browser, tabs, group)
}

fn report(name: &str, frames: &[u64]) -> usize {
    let busiest = frames.iter().copied().max().unwrap_or(0) as usize;
    eprintln!("{name}: rows rebuilt per frame {frames:?}");
    busiest
}

const STATIC_ROWS_ABOVE: usize = 6;

#[gpui::test]
fn a_fold_away_from_the_pointer_rebuilds_only_the_rows_it_moves(cx: &mut TestAppContext) {
    let (browser, _, group) = bottom_group(cx);
    pointer_on_the_page(&browser, cx);
    rebuilds_per_frame(&browser, cx, 4);
    browser.act(
        cx,
        Action::UpdateGroup {
            group,
            patch: ardia_state::actions::GroupPatch {
                collapsed: Some(true),
                ..Default::default()
            },
        },
    );
    let frames = rebuilds_per_frame(&browser, cx, 12);
    let busiest = report("fold away from the pointer", &frames[1..]);
    assert!(
        busiest < STATIC_ROWS_ABOVE,
        "a fold frame rebuilt {busiest} rows; the {STATIC_ROWS_ABOVE} rows above the group never move"
    );
}

#[gpui::test]
fn a_clicked_fold_rebuilds_only_the_rows_it_moves(cx: &mut TestAppContext) {
    let (browser, _, _) = bottom_group(cx);
    let header = browser.drawn(cx, "group-header");
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(header.center(), None, Modifiers::none());
    visual.run_until_parked();
    rebuilds_per_frame(&browser, cx, 4);
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(header.center(), MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_up(header.center(), MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    let frames = rebuilds_per_frame(&browser, cx, 12);
    let busiest = report("clicked fold", &frames[1..]);
    assert!(
        busiest < STATIC_ROWS_ABOVE,
        "a fold frame rebuilt {busiest} rows; the {STATIC_ROWS_ABOVE} rows above the group never move"
    );
}

fn long_list_with_the_active_row_out_of_view(cx: &mut TestAppContext) -> (Browser, Vec<TabId>) {
    let browser = Browser::open(cx);
    let tabs: Vec<TabId> = (0..40)
        .map(|i| browser.new_tab(cx, &format!("https://long{i}.test/page")))
        .collect();
    browser.activate_tab(cx, &tabs[39]);
    browser.redraw(cx);
    browser.settle_rows(cx);
    let list = browser.drawn(cx, "sidebar-list");
    let mut visual = browser.visual(cx);
    for _ in 0..4 {
        visual.simulate_event(gpui::ScrollEvent {
            position: list.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(1500.))),
            ..Default::default()
        });
        visual.run_until_parked();
    }
    let settle = Duration::from_millis(crate::sidebar::selected_pill::SETTLE_MS + 50);
    crate::sidebar::motion_clock::advance(settle);
    cx.executor().advance_clock(settle);
    rebuilds_per_frame(&browser, cx, 20);
    pointer_on_the_page(&browser, cx);
    outlast_page_focus_wait(cx);
    rebuilds_per_frame(&browser, cx, 20);
    (browser, tabs)
}

#[gpui::test]
fn the_selected_pill_leaving_rebuilds_no_rows(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, tabs) = long_list_with_the_active_row_out_of_view(cx);
    assert!(
        browser.bounds(cx, "selected-row-pill").is_some(),
        "the pill points at the selected row below"
    );
    browser.activate_tab(cx, &tabs[1]);
    let exit = Duration::from_millis(crate::sidebar::selected_pill::EXIT_MS);
    let exit_frames = exit.as_micros().div_ceil(FRAME.as_micros()) as usize + 2;
    rebuilds_per_frame(&browser, cx, 1);
    assert!(
        browser.bounds(cx, "selected-row-pill").is_some(),
        "the pill animates away instead of vanishing"
    );
    let frames = rebuilds_per_frame(&browser, cx, exit_frames - 1);
    let busiest = report("pill leaving", &frames);
    assert!(
        browser.bounds(cx, "selected-row-pill").is_none(),
        "the pill has gone"
    );
    assert_eq!(
        busiest, 0,
        "the pill's exit redraws only itself, never the rows"
    );
}

fn pill_glass(browser: &Browser, cx: &mut TestAppContext) -> (Vec<f32>, usize) {
    let pill = browser
        .bounds(cx, "selected-row-pill")
        .expect("the pill shows");
    cx.in_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let center = pill.scale(window.scale_factor()).center();
        let scene = window.rendered_scene();
        let above_rows = scene
            .groups
            .iter()
            .filter(|group| {
                group
                    .surface
                    .is_some_and(|glass| glass.bounds.contains(&center))
            })
            .map(|group| group.alpha)
            .collect();
        let under_rows = scene
            .liquid_glass_regions
            .iter()
            .filter(|glass| glass.bounds.contains(&center))
            .count();
        (above_rows, under_rows)
    })
}

#[gpui::test]
fn the_selected_pill_frosts_the_rows_under_it_through_its_whole_fade(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, tabs) = long_list_with_the_active_row_out_of_view(cx);
    browser.visual(cx).composite_mac_glass(true);
    crate::look::note_liquid_glass_available(true);
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new().set("glassTintAmount", 0.5),
    );
    rebuilds_per_frame(&browser, cx, 2);
    assert_eq!(
        pill_glass(&browser, cx),
        (vec![1.0], 0),
        "the resting pill is one glass surface above the row titles, with none beneath them"
    );
    let (style, tint) = browser.visual(cx).update(|window, _| {
        window
            .rendered_scene()
            .groups
            .iter()
            .find_map(|group| group.surface)
            .map(|glass| (glass.style, glass.tint))
            .expect("the pill's glass")
    });
    assert_eq!(
        style,
        gpui::LiquidGlassStyle::Clear,
        "the pill bends the titles under it instead of fogging them out"
    );
    assert!(
        tint.is_some_and(|tint| tint.a <= 0.2),
        "a heavier tint turns the pill near-solid: {tint:?}"
    );
    browser.activate_tab(cx, &tabs[1]);
    let mut fading = Vec::new();
    for _ in 0..12 {
        rebuilds_per_frame(&browser, cx, 1);
        if browser.bounds(cx, "selected-row-pill").is_none() {
            break;
        }
        fading.push(pill_glass(&browser, cx));
    }
    assert!(
        fading
            .iter()
            .any(|(above, _)| above.iter().any(|alpha| *alpha < 1.0)),
        "the pill fades out: {fading:?}"
    );
    assert!(
        fading
            .iter()
            .all(|(above, under)| above.len() == 1 && *under == 0),
        "the pill keeps frosting the titles while it fades: {fading:?}"
    );
}

#[gpui::test]
fn the_selected_pill_leaves_where_it_rested_when_the_list_returns_to_the_top(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let tabs: Vec<TabId> = (0..40)
        .map(|i| browser.new_tab(cx, &format!("https://long{i}.test/page")))
        .collect();
    browser.activate_tab(cx, &tabs[0]);
    browser.redraw(cx);
    browser.settle_rows(cx);
    let list = browser.drawn(cx, "sidebar-list");
    let mut visual = browser.visual(cx);
    let scroll = |visual: &mut gpui::VisualTestContext, dy: f32| {
        visual.simulate_event(gpui::ScrollEvent {
            position: list.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        });
        visual.run_until_parked();
    };
    for _ in 0..4 {
        scroll(&mut visual, -1500.);
    }
    let settle = Duration::from_millis(crate::sidebar::selected_pill::SETTLE_MS + 50);
    crate::sidebar::motion_clock::advance(settle);
    cx.executor().advance_clock(settle);
    rebuilds_per_frame(&browser, cx, 20);
    let rested = browser
        .bounds(cx, "selected-row-pill")
        .expect("the pill points up at the selected row")
        .origin
        .y;
    let mut visual = browser.visual(cx);
    for _ in 0..4 {
        scroll(&mut visual, 1500.);
    }
    let mut seen = Vec::new();
    for _ in 0..12 {
        rebuilds_per_frame(&browser, cx, 1);
        if let Some(pill) = browser.bounds(cx, "selected-row-pill") {
            seen.push(pill.origin.y);
        }
    }
    let drift = px(crate::sidebar::selected_pill::EXIT_DROP + 1.);
    assert!(
        !seen.is_empty(),
        "the pill stays on screen while it shrinks away"
    );
    assert!(
        seen.iter().all(|y| (*y - rested).abs() <= drift),
        "the pill shrinks where it rested at {rested:?}, never jumping: {seen:?}"
    );
}
