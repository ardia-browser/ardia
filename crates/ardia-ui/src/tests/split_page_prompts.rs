use ardia_engine::{DevToolsLayout, Rect as EngineRect};
use ardia_state::model::Orientation;
use ardia_state::{Action, PageUpdate, TabId};
use gpui::TestAppContext;

use super::support::{handle_of, send_and_park as send};
use crate::msg::Msg;
use crate::site::model::{PageSelection, PermissionAsk, SelectionRect};
use crate::site::{SiteMsg, SitePage};
use crate::tests::support::{Browser, SteppedClock};
use crate::window::layout::Rect;

fn split_browser(
    cx: &mut TestAppContext,
    orientation: Orientation,
) -> (SteppedClock, Browser, TabId, TabId) {
    let clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let first = browser.new_tab(cx, "https://first-pane.example/");
    let second = browser.new_tab(cx, "https://second-pane.example/");
    let tabs = vec![first.clone(), second.clone()];
    browser.act(cx, Action::SplitTabs { tabs, orientation });
    browser.act(
        cx,
        Action::ActivateTab {
            tab: second.clone(),
        },
    );
    browser.settle_split_motion(cx);
    browser.redraw(cx);
    (clock, browser, first, second)
}

fn pane_of(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> Rect {
    browser.view(cx, |view| {
        let page = view.layout.expect("laid out").page();
        view.active_pane(page, tab)
    })
}

fn inside(bounds: gpui::Bounds<gpui::Pixels>, pane: Rect) -> bool {
    let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
    let (right, bottom) = (f32::from(bounds.right()), f32::from(bounds.bottom()));
    left >= pane.x - 0.5
        && right <= pane.right() + 0.5
        && top >= pane.y - 0.5
        && bottom <= pane.y + pane.h + 0.5
}

#[gpui::test]
fn selection_bar_follows_the_selection_into_the_focused_pane(cx: &mut TestAppContext) {
    let (_clock, browser, first, second) = split_browser(cx, Orientation::Horizontal);
    let (left, right) = (
        pane_of(&browser, cx, &first),
        pane_of(&browser, cx, &second),
    );
    assert!(right.x > left.right(), "the second tab is the right pane");
    browser.host.set_page_selection(
        second,
        Some(PageSelection {
            text: "split view".into(),
            rect: SelectionRect {
                x: 40.0,
                y: 160.0,
                width: 80.0,
                height: 16.0,
            },
        }),
    );
    send(&browser, cx, Msg::Site(SiteMsg::SelectionChanged));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    browser.redraw(cx);
    let bar = browser.drawn(cx, "selection-bar");
    assert!(
        inside(bar, right),
        "the bar sits over the right pane's selection, not over the left pane: {bar:?} vs {right:?}"
    );
}

#[gpui::test]
fn permission_prompt_opens_in_the_pane_that_asks(cx: &mut TestAppContext) {
    let (_clock, browser, first, second) = split_browser(cx, Orientation::Horizontal);
    let right = pane_of(&browser, cx, &second);
    assert!(right.x > pane_of(&browser, cx, &first).right());
    browser.host.set_site_page(
        second,
        Some(SitePage {
            permission: Some(PermissionAsk {
                id: "req-split".into(),
                origin: "https://second-pane.example".into(),
                permissions: vec!["camera".into()],
            }),
            ..SitePage::default()
        }),
    );
    browser.redraw(cx);
    let prompt = browser.drawn(cx, "site-permission-prompt");
    assert!(
        inside(prompt, right),
        "the prompt belongs to the right pane: {prompt:?} vs {right:?}"
    );
}

#[gpui::test]
fn prompts_in_a_lower_pane_clear_its_own_toolbar(cx: &mut TestAppContext) {
    let (_clock, browser, _, second) = split_browser(cx, Orientation::Vertical);
    let (lower, bar) = browser.view(cx, |view| {
        let layout = view.layout.expect("laid out");
        let page = layout.page();
        let pane = view.active_pane(page, &second);
        let local = Rect::new(pane.x - page.x, pane.y - page.y, pane.w, pane.h);
        let tab = view.state.tab(second.as_str()).expect("tab").clone();
        let bar = crate::content::toolbar::PaneBadges::new(&tab, false).bar_height(
            &view.state,
            &layout,
            local,
        );
        (pane, bar)
    });
    browser.host.set_site_page(
        second,
        Some(SitePage {
            permission: Some(PermissionAsk {
                id: "req-lower".into(),
                origin: "https://second-pane.example".into(),
                permissions: vec!["camera".into()],
            }),
            ..SitePage::default()
        }),
    );
    browser.redraw(cx);
    let prompt = browser.drawn(cx, "site-permission-prompt");
    assert!(
        f32::from(prompt.top()) >= lower.y + bar - 0.5,
        "the prompt sits below the lower pane's own bar ({bar}): {prompt:?} vs {lower:?}"
    );
    assert!(inside(prompt, lower));
}

#[gpui::test]
fn a_peek_starts_at_the_click_in_the_pane_below_its_toolbar_at_any_scale(cx: &mut TestAppContext) {
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let (_clock, browser, first, second) = split_browser(cx, orientation);
        let lower = orientation == Orientation::Vertical;
        browser.view(cx, |view| {
            let layout = view.layout.expect("laid out");
            let page = layout.page();
            let start = |source: Option<&TabId>, scale: f32, window_scale: f32| {
                let before = crate::scale::current();
                crate::scale::set(scale);
                let peek = ardia_state::windows::PeekCard {
                    tab_id: TabId::new("p"),
                    source_tab_id: source.cloned(),
                    click_px: Some([100.0, 50.0]),
                };
                let at = view.peek_start(&layout, page, &peek, window_scale);
                crate::scale::set(before);
                at.expect("a start point")
            };
            for (scale, window_scale) in [
                (1.0, 1.0),
                (1.0, 1.5),
                (1.0, 2.0),
                (1.25, 1.0),
                (1.25, 1.5),
                (1.25, 2.0),
            ] {
                let (x, y) = (100.0 / window_scale / scale, 50.0 / window_scale / scale);
                for tab in [&first, &second] {
                    let pane = view.active_pane(page, tab);
                    let local = Rect::new(pane.x - page.x, pane.y - page.y, pane.w, pane.h);
                    let listed = view.state.tab(tab.as_str()).expect("tab");
                    let bar = crate::content::toolbar::PaneBadges::new(listed, false).bar_height(
                        &view.state,
                        &layout,
                        local,
                    );
                    assert_eq!(bar > 0.0, lower && tab == &second);
                    let [left, top] = start(Some(tab), scale, window_scale);
                    assert!(
                        (left - (pane.x + x)).abs() < 0.01,
                        "{tab} at {scale}, {window_scale}"
                    );
                    assert!(
                        (top - (pane.y + bar + y)).abs() < 0.01,
                        "{tab} at {scale}, {window_scale}"
                    );
                }
                let [left, top] = start(None, scale, window_scale);
                assert!((left - (page.x + x)).abs() < 0.01 && (top - (page.y + y)).abs() < 0.01);
            }
        });
    }
}

#[gpui::test]
fn a_peek_starts_at_the_click_in_the_page_beside_docked_devtools(cx: &mut TestAppContext) {
    const DOCK: f32 = 120.0;

    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let (_clock, browser, first, second) = split_browser(cx, orientation);
        for tab in [&first, &second] {
            browser.host.set_native_views(
                tab.clone(),
                Some(handle_of(0x4600_0100)),
                Some(handle_of(0x4600_0200)),
            );
        }

        browser.view(cx, |view| {
            let layout = view.layout.expect("laid out");
            let page = layout.page();
            let start = |tab: &TabId, click: [f32; 2]| {
                let peek = ardia_state::windows::PeekCard {
                    tab_id: TabId::new("p"),
                    source_tab_id: Some(tab.clone()),
                    click_px: Some(click),
                };
                view.peek_start(&layout, page, &peek, 2.0)
                    .expect("a start point")
            };

            for scale in [1.0, 1.25] {
                for tab in [&first, &second] {
                    let pane = view.active_pane(page, tab);
                    let local = Rect::new(pane.x - page.x, pane.y - page.y, pane.w, pane.h);
                    let listed = view.state.tab(tab.as_str()).expect("tab");
                    let bar = crate::content::toolbar::PaneBadges::new(listed, false).bar_height(
                        &view.state,
                        &layout,
                        local,
                    );
                    let (w, h) = (pane.w * scale, (pane.h - bar) * scale);

                    for (side, x, y, width, height) in [
                        ("left", DOCK, 0.0, w - DOCK, h),
                        ("top", 0.0, DOCK, w, h - DOCK),
                        ("right", 0.0, 0.0, w - DOCK, h),
                        ("bottom", 0.0, 0.0, w, h - DOCK),
                    ] {
                        let rect = |x: f32, y: f32, w: f32, h: f32| {
                            EngineRect::new(x.into(), y.into(), w.into(), h.into())
                        };
                        browser.host.set_devtools_layout(
                            tab.clone(),
                            Some(DevToolsLayout {
                                devtools: rect(0.0, 0.0, w, h),
                                page: rect(x, y, width, height),
                            }),
                        );
                        let _ = browser.host.take_devtools_sizes();

                        let before = crate::scale::current();
                        crate::scale::set(scale);
                        let near = start(tab, [100.0, 50.0]);
                        let past_the_page = start(tab, [1.0e6, 1.0e6]);
                        crate::scale::set(before);

                        let corner = [pane.x + x / scale, pane.y + bar + y / scale];
                        let expected_near = [corner[0] + 50.0 / scale, corner[1] + 25.0 / scale];
                        let expected_edge = [corner[0] + width / scale, corner[1] + height / scale];
                        for (got, want) in [(near, expected_near), (past_the_page, expected_edge)] {
                            assert!(
                                (got[0] - want[0]).abs() < 0.01 && (got[1] - want[1]).abs() < 0.01,
                                "{tab} with DevTools on the {side} at {scale}: {got:?} vs {want:?}"
                            );
                        }

                        let sizes = browser.host.take_devtools_sizes();
                        assert!(!sizes.is_empty(), "the DevTools layout was never asked for");
                        for size in sizes {
                            assert!((size[0] - w).abs() < 0.01 && (size[1] - h).abs() < 0.01);
                        }
                    }
                }
            }
        });
    }
}

fn assert_a_peek_starts_beside_left_docked_devtools(
    browser: &Browser,
    cx: &mut TestAppContext,
    tab: &TabId,
) {
    const DOCK: f32 = 120.0;

    browser.host.set_native_views(
        tab.clone(),
        Some(handle_of(0x4600_0100)),
        Some(handle_of(0x4600_0200)),
    );
    browser.view(cx, |view| {
        let layout = view.layout.expect("laid out");
        let page = layout.page();
        let scale = crate::scale::current();
        let (w, h) = (f64::from(page.w * scale), f64::from(page.h * scale));
        browser.host.set_devtools_layout(
            tab.clone(),
            Some(DevToolsLayout {
                devtools: EngineRect::new(0.0, 0.0, w, h),
                page: EngineRect::new(DOCK.into(), 0.0, w - f64::from(DOCK), h),
            }),
        );

        let peek = ardia_state::windows::PeekCard {
            tab_id: TabId::new("p"),
            source_tab_id: Some(tab.clone()),
            click_px: Some([100.0, 50.0]),
        };
        let [left, top] = view.peek_start(&layout, page, &peek, 2.0).expect("a start");
        let (x, y) = (page.x + (DOCK + 50.0) / scale, page.y + 25.0 / scale);
        assert!(
            (left - x).abs() < 0.01 && (top - y).abs() < 0.01,
            "[{left}, {top}] vs [{x}, {y}]"
        );
    });
}

#[gpui::test]
fn a_peek_from_an_unsplit_tab_starts_beside_docked_devtools(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://alone.example/");
    browser.redraw(cx);

    assert_a_peek_starts_beside_left_docked_devtools(&browser, cx, &tab);
}

#[gpui::test]
fn a_peek_from_a_full_screen_pane_starts_beside_docked_devtools(cx: &mut TestAppContext) {
    let (_clock, browser, _, second) = split_browser(cx, Orientation::Horizontal);
    let update = PageUpdate {
        fullscreen: Some(true),
        ..PageUpdate::default()
    };
    browser.update_page(cx, &second, update);
    browser.redraw(cx);

    assert_a_peek_starts_beside_left_docked_devtools(&browser, cx, &second);
}

#[gpui::test]
fn a_peek_from_a_full_screen_pane_starts_from_the_page_it_fills(cx: &mut TestAppContext) {
    let (_clock, browser, _, second) = split_browser(cx, Orientation::Horizontal);
    let update = PageUpdate {
        fullscreen: Some(true),
        ..PageUpdate::default()
    };
    browser.update_page(cx, &second, update);
    browser.redraw(cx);
    browser.view(cx, |view| {
        let layout = view.layout.expect("laid out");
        let page = layout.page();
        let peek = ardia_state::windows::PeekCard {
            tab_id: TabId::new("p"),
            source_tab_id: Some(second.clone()),
            click_px: Some([100.0, 50.0]),
        };
        let [left, top] = view.peek_start(&layout, page, &peek, 2.0).expect("a start");
        let scale = crate::scale::current();
        assert!((left - (page.x + 50.0 / scale)).abs() < 0.01);
        assert!((top - (page.y + 25.0 / scale)).abs() < 0.01);
    });
}

fn ask_camera(browser: &Browser, tab: &TabId, id: &str) {
    browser.host.set_site_page(
        tab.clone(),
        Some(SitePage {
            permission: Some(PermissionAsk {
                id: id.into(),
                origin: "https://pane.example".into(),
                permissions: vec!["camera".into()],
            }),
            ..SitePage::default()
        }),
    );
}

#[gpui::test]
fn a_full_screen_pane_shows_its_own_prompt_over_the_whole_page(cx: &mut TestAppContext) {
    let (_clock, browser, first, second) = split_browser(cx, Orientation::Horizontal);
    let fullscreen = Some(true);
    let update = PageUpdate {
        fullscreen,
        ..PageUpdate::default()
    };
    browser.update_page(cx, &first, update);
    browser.redraw(cx);
    ask_camera(&browser, &first, "req-full");
    browser.redraw(cx);
    let page = browser.view(cx, |view| view.layout.expect("laid out").page());
    let prompt = browser.drawn(cx, "site-permission-prompt");
    assert!(
        inside(prompt, page),
        "the full-screen tab's prompt shows over the page it fills: {prompt:?} vs {page:?}"
    );
    browser.host.set_site_page(first, None);
    ask_camera(&browser, &second, "req-hidden");
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "site-permission-prompt").is_none(),
        "the active pane is hidden behind the full-screen tab, so its prompt waits"
    );
}
