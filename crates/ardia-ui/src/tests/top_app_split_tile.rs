use ardia_state::model::{Orientation, TabPin};
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use ardia_theme::layout::sidebar;
use gpui::AppContext as _;
use gpui::{TestAppContext, px};

use super::support::{Browser, id_selector as selector};
use crate::sidebar::row_look;

fn top_apps(browser: &Browser, cx: &mut TestAppContext, urls: &[&str]) -> Vec<TabId> {
    let tiles: Vec<TabId> = urls.iter().map(|url| browser.new_tab(cx, url)).collect();
    for tab in &tiles {
        browser.act(
            cx,
            Action::SetPin {
                tab: tab.clone(),
                pin: Some(TabPin::Tile { folder: None }),
            },
        );
    }
    browser.settle_rows(cx);
    tiles
}

fn split(browser: &Browser, cx: &mut TestAppContext, panes: &[&TabId]) -> &'static str {
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: panes.iter().map(|tab| (*tab).clone()).collect(),
            orientation: Orientation::Horizontal,
        },
    );
    browser.settle_rows(cx);
    let split = browser
        .state()
        .split_of(panes[0].as_str())
        .expect("a split")
        .id
        .clone();
    selector("tile-split", split.as_str())
}

fn focus(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser.act(cx, Action::ActivateTab { tab: tab.clone() });
    browser.settle_rows(cx);
}

#[gpui::test]
fn two_top_apps_in_a_split_draw_as_one_card_with_the_tiles_where_they_were(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let tiles = top_apps(
        &browser,
        cx,
        &[
            "https://mail.test/",
            "https://chat-a.test/",
            "https://chat-b.test/",
        ],
    );
    let tile = |browser: &Browser, cx: &mut TestAppContext, tab: &TabId| {
        browser
            .bounds(cx, selector("tile", tab.as_str()))
            .expect("a tile")
    };
    let before: Vec<_> = tiles.iter().map(|tab| tile(&browser, cx, tab)).collect();
    let card = split(&browser, cx, &[&tiles[1], &tiles[2]]);
    let frame = browser.bounds(cx, card).expect("one card for the split");
    let after: Vec<_> = tiles.iter().map(|tab| tile(&browser, cx, tab)).collect();
    assert_eq!(after, before, "joining moves no tile");
    assert_eq!(frame.left(), after[1].left());
    assert_eq!(frame.right(), after[2].right());
    assert!(after[0].right() < frame.left(), "Mail stays its own tile");
    let divider = browser
        .bounds(cx, "tile-split-divider")
        .expect("a divider between the panes");
    assert_eq!(divider.left(), after[1].right());
    assert_eq!(divider.size.width, px(sidebar::PINNED_TILE_GAP));
}

#[gpui::test]
fn the_split_card_stays_lit_whichever_pane_has_focus(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tiles = top_apps(
        &browser,
        cx,
        &[
            "https://mail.test/",
            "https://chat-a.test/",
            "https://chat-b.test/",
        ],
    );
    let card = split(&browser, cx, &[&tiles[1], &tiles[2]]);
    let frame = browser.bounds(cx, card).expect("one card for the split");
    for pane in [&tiles[1], &tiles[2], &tiles[1]] {
        focus(&browser, cx, pane);
        assert_eq!(
            browser.bounds(cx, "tile-split-lit"),
            Some(frame),
            "the whole card is lit with {} focused",
            pane.as_str()
        );
    }
    focus(&browser, cx, &tiles[0]);
    assert_eq!(
        browser.bounds(cx, "tile-split-lit"),
        None,
        "the card rests once another page is shown"
    );
    assert_eq!(browser.bounds(cx, card), Some(frame), "and stays one card");
}

#[gpui::test]
fn split_top_apps_that_are_not_neighbours_stay_separate_tiles(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tiles = top_apps(
        &browser,
        cx,
        &[
            "https://chat-a.test/",
            "https://mail.test/",
            "https://chat-b.test/",
        ],
    );
    let card = split(&browser, cx, &[&tiles[0], &tiles[2]]);
    assert_eq!(browser.bounds(cx, card), None);
    assert_eq!(browser.bounds(cx, "tile-split-divider"), None);
}

#[gpui::test]
fn a_sleeping_split_with_no_closed_tiles_draws_no_divider(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("closedTopAppTiles", false),
            from_sync: false,
        },
    );
    let tiles = top_apps(
        &browser,
        cx,
        &[
            "https://mail.test/",
            "https://chat-a.test/",
            "https://chat-b.test/",
        ],
    );
    split(&browser, cx, &[&tiles[1], &tiles[2]]);
    assert!(
        browser.bounds(cx, "tile-split-divider-line").is_some(),
        "a shown split draws its divider"
    );
    focus(&browser, cx, &tiles[0]);
    browser.act(
        cx,
        Action::ForgetPages {
            tabs: vec![tiles[1].clone(), tiles[2].clone()],
        },
    );
    browser.settle_rows(cx);
    let state = browser.state();
    for pane in &tiles[1..] {
        let tab = state.tab(pane.as_str()).expect("the pane");
        assert!(
            row_look::closed_top_app(&state, tab),
            "{} draws no closed tile",
            pane.as_str()
        );
    }
    assert_eq!(
        browser.bounds(cx, "tile-split-divider-line"),
        None,
        "no divider floats between closed panes"
    );
    assert!(
        browser.bounds(cx, "tile-split-divider").is_some(),
        "the gap keeps its place"
    );
}

fn faces(
    browser: &Browser,
    cx: &mut TestAppContext,
    selector: &'static str,
) -> Vec<(f32, f32, f32, f32, gpui::Background, f32)> {
    let element = browser.bounds(cx, selector).expect("drawn");
    let (quads, scale) = cx
        .update_window(browser.handle.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            (window.painted_quads(), window.scale_factor())
        })
        .expect("the window is open");
    let (left, top) = (f32::from(element.left()), f32::from(element.top()));
    let (right, bottom) = (f32::from(element.right()), f32::from(element.bottom()));
    quads
        .into_iter()
        .filter_map(|quad| {
            let x = quad.bounds.origin.x.0 / scale;
            let y = quad.bounds.origin.y.0 / scale;
            let w = quad.bounds.size.width.0 / scale;
            let h = quad.bounds.size.height.0 / scale;
            let inside =
                x >= left - 0.5 && y >= top - 0.5 && x + w <= right + 0.5 && y + h <= bottom + 0.5;
            let painted = quad.background.as_solid().is_some_and(|fill| fill.a > 0.0);
            (inside && painted).then(|| {
                (
                    x - left,
                    y - top,
                    w,
                    h,
                    quad.background,
                    quad.corner_radii.top_left.0 / scale,
                )
            })
        })
        .collect()
}

#[gpui::test]
fn a_top_app_split_with_a_tab_draws_the_other_pane_as_part_of_the_selection(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let tiles = top_apps(&browser, cx, &["https://app.test/", "https://idle.test/"]);
    let (app, idle_tile) = (&tiles[0], &tiles[1]);
    let page = browser.new_tab(cx, "https://page.test/");
    let idle_row = browser.new_tab(cx, "https://idle-row.test/");
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![app.clone(), page.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    browser.settle_rows(cx);
    assert_eq!(
        browser.state().tabs[app].pin,
        Some(TabPin::Tile { folder: None }),
        "the Top App stays a tile"
    );

    focus(&browser, cx, &page);
    let partner = faces(&browser, cx, selector("tile", app.as_str()));
    let control = faces(&browser, cx, selector("tile", idle_tile.as_str()));
    assert_ne!(
        partner, control,
        "the Top App in the split draws apart from an idle tile"
    );

    focus(&browser, cx, app);
    let partner = faces(&browser, cx, selector("tab-row", page.as_str()));
    let control = faces(&browser, cx, selector("tab-row", idle_row.as_str()));
    assert_ne!(
        partner, control,
        "the tab in the split draws apart from an idle row"
    );
}
