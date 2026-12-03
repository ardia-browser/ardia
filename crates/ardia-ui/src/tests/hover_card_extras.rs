use std::sync::Arc;
use std::time::Duration;

use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px};

use super::support::{Browser, tab_row};
use crate::host_data::TabMemory;

fn picture() -> Arc<gpui::RenderImage> {
    Arc::new(gpui::RenderImage::new([image::Frame::new(
        image::RgbaImage::new(16, 10),
    )]))
}

fn turn_on(browser: &Browser, cx: &mut TestAppContext, on: bool) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("showPagePreviewInTabHoverMenu", on)
                .set("showMemoryUsageInTabHoverMenu", on),
            from_sync: false,
        },
    );
}

fn hover_until_shown(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> Bounds<Pixels> {
    let row = tab_row(browser, cx, tab);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(row.center(), None, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(
        row.center() + point(px(2.), px(0.)),
        None,
        Modifiers::none(),
    );
    let mut waited = 0;
    loop {
        if let Some(card) = visual.debug_bounds("tab-hover-card") {
            return card;
        }
        visual.executor().advance_clock(Duration::from_millis(10));
        visual.run_until_parked();
        waited += 10;
        assert!(waited < 2000, "the card shows once the pointer rests");
    }
}

fn card_after(browser: &Browser, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.executor().advance_clock(Duration::from_millis(400));
    visual.run_until_parked();
    visual
        .debug_bounds("tab-hover-card")
        .expect("the card stays open")
}

#[gpui::test]
fn a_card_never_moves_when_its_figure_lands_its_picture_goes_stale_or_the_rows_turn_off(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx, true);
    let first = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    browser.host.set_tab_hover_preview(&first, Some(picture()));
    browser
        .host
        .set_tab_memory(&first, Some(TabMemory::Measuring));
    let shown = hover_until_shown(&browser, cx, &first);
    assert!(browser.bounds(cx, "hover-card-preview").is_some());
    assert!(browser.bounds(cx, "hover-card-memory").is_some());
    card_after(&browser, cx);
    assert!(
        !browser.host.remembered_pictures().contains(&first),
        "hovering never asks for a picture"
    );

    let asked = browser.host.memory_asks();
    browser
        .host
        .set_tab_memory(&first, Some(TabMemory::Bytes(97_400_000)));
    assert_eq!(
        card_after(&browser, cx),
        shown,
        "a figure arriving moves nothing"
    );
    assert!(
        browser.host.memory_asks() > asked,
        "the card drew again when the figure arrived"
    );

    browser.host.set_tab_hover_preview(&first, None);
    assert_eq!(
        card_after(&browser, cx),
        shown,
        "a stale picture leaves its slot"
    );
    assert!(browser.bounds(cx, "hover-card-preview").is_some());

    turn_on(&browser, cx, false);
    assert_eq!(
        card_after(&browser, cx),
        shown,
        "turning the rows off moves nothing"
    );
    assert!(
        browser.bounds(cx, "hover-card-memory").is_none(),
        "the line clears at once"
    );
    let asked = browser.host.memory_asks();
    browser.redraw(cx);
    assert_eq!(
        browser.host.memory_asks(),
        asked,
        "and nothing more is read"
    );
}

#[gpui::test]
fn with_both_rows_off_a_card_asks_for_nothing_and_has_no_new_slots(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    browser.host.set_tab_hover_preview(&first, Some(picture()));
    browser
        .host
        .set_tab_memory(&first, Some(TabMemory::Bytes(1)));
    hover_until_shown(&browser, cx, &first);
    assert!(browser.bounds(cx, "hover-card-preview").is_none());
    assert!(browser.bounds(cx, "hover-card-memory").is_none());
    assert_eq!(browser.host.memory_asks(), 0);
}

#[gpui::test]
fn a_card_with_nothing_to_show_has_no_preview_slot(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx, true);
    let first = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    let shown = hover_until_shown(&browser, cx, &first);
    assert!(browser.bounds(cx, "hover-card-preview").is_none());
    assert!(browser.bounds(cx, "hover-card-memory").is_none());
    browser.host.set_tab_hover_preview(&first, Some(picture()));
    assert_eq!(
        card_after(&browser, cx),
        shown,
        "a picture arriving while the card is open waits for the next hover"
    );
    assert!(browser.bounds(cx, "hover-card-preview").is_none());
}

#[gpui::test]
fn a_strip_card_keeps_its_slots_and_size_while_its_figure_lands(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx, true);
    let first = browser.active();
    let other = browser.new_tab(cx, "https://b.test/");
    browser.act(cx, Action::ActivateTab { tab: first });
    browser.keys(cx, "shift-cmd-s");
    browser.host.set_tab_hover_preview(&other, Some(picture()));
    browser
        .host
        .set_tab_memory(&other, Some(TabMemory::Measuring));
    let chip_selector: &'static str =
        Box::leak(format!("strip-tab:{}", other.as_str()).into_boxed_str());
    let chip = browser.bounds(cx, chip_selector).expect("the chip");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(chip.center(), None, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(
        chip.center() + point(px(1.), px(0.)),
        None,
        Modifiers::none(),
    );
    let mut waited = 0;
    let shown = loop {
        if let Some(card) = visual.debug_bounds("strip-hover-card") {
            break card;
        }
        visual.executor().advance_clock(Duration::from_millis(10));
        visual.run_until_parked();
        waited += 10;
        assert!(waited < 2000, "the strip card shows once the pointer rests");
    };
    visual.executor().advance_clock(Duration::from_millis(400));
    visual.run_until_parked();
    let shown = visual.debug_bounds("strip-hover-card").unwrap_or(shown);
    assert!(visual.debug_bounds("hover-card-preview").is_some());
    assert!(visual.debug_bounds("hover-card-memory").is_some());
    browser
        .host
        .set_tab_memory(&other, Some(TabMemory::Bytes(1_288_490_189)));
    browser.host.set_tab_hover_preview(&other, None);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.executor().advance_clock(Duration::from_millis(400));
    visual.run_until_parked();
    assert_eq!(
        visual.debug_bounds("strip-hover-card"),
        Some(shown),
        "a figure landing and a picture going stale move nothing"
    );
    assert!(
        visual.debug_bounds("hover-card-preview").is_some(),
        "the slot stays"
    );
}

#[gpui::test]
fn the_last_preview_leaves_the_atlas_when_another_card_draws_one(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    turn_on(&browser, cx, true);
    let first = browser.new_tab(cx, "https://example.org/");
    let second = browser.new_tab(cx, "https://example.com/");
    browser.new_tab(cx, "https://example.net/");
    browser.settle_rows(cx);
    let (one, two) = (picture(), picture());
    browser
        .host
        .set_tab_hover_preview(&first, Some(Arc::clone(&one)));
    browser
        .host
        .set_tab_hover_preview(&second, Some(Arc::clone(&two)));
    let in_atlas = |cx: &mut TestAppContext, image: &Arc<gpui::RenderImage>| {
        browser
            .handle
            .update(cx, |_, window, _| window.has_image_atlas_entry(image))
            .expect("the window is open")
    };
    hover_until_shown(&browser, cx, &first);
    card_after(&browser, cx);
    assert!(in_atlas(cx, &one));
    let window = browser.window.as_str().to_owned();
    let row = tab_row(&browser, cx, &second);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    let mut waited = 0;
    while crate::sidebar::hover_card::shown_tab(&window) != Some(second.clone()) {
        visual.simulate_mouse_move(
            row.center() + point(px((waited % 3) as f32), px(0.)),
            None,
            Modifiers::none(),
        );
        visual.executor().advance_clock(Duration::from_millis(50));
        visual.run_until_parked();
        waited += 50;
        assert!(waited < 4000, "the second card shows");
    }
    card_after(&browser, cx);
    assert!(in_atlas(cx, &two));
    assert!(!in_atlas(cx, &one), "the first card's picture was released");
}
