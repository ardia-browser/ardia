use std::sync::Arc;
use std::time::Duration;

use ardia_state::TabId;
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, point, px};

use super::support::{Browser, InWindow, MacGlass, near};

const PREVIEW: &str = "hover-card-preview";

fn picture() -> Arc<gpui::RenderImage> {
    Arc::new(gpui::RenderImage::new([image::Frame::new(
        image::RgbaImage::new(4, 3),
    )]))
}

fn open_with_previews(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("showPagePreviewInTabHoverMenu", true),
            from_sync: false,
        },
    );
    browser
}

fn rest_on(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser.settle_rows(cx);
    let selector: &'static str = Box::leak(format!("tab-row:{}", tab.as_str()).into_boxed_str());
    let row = browser.drawn(cx, selector);
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(row.center(), None, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(
        row.center() + point(px(2.), px(0.)),
        None,
        Modifiers::none(),
    );
    for _ in 0..200 {
        visual.executor().advance_clock(Duration::from_millis(10));
        visual.run_until_parked();
        if visual.debug_bounds("tab-hover-card").is_some() {
            visual.executor().advance_clock(Duration::from_millis(400));
            visual.run_until_parked();
            return;
        }
    }
    panic!("the card shows once the pointer rests");
}

#[gpui::test]
fn a_picture_that_arrives_late_appears_on_the_open_card(cx: &mut TestAppContext) {
    let browser = open_with_previews(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    rest_on(&browser, cx, &tab);
    assert!(browser.host.wanted_saved_pictures().contains(&tab));
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_none());

    browser.host.set_tab_picture(&tab, picture());
    cx.run_until_parked();
    assert!(
        browser.visual(cx).debug_bounds(PREVIEW).is_some(),
        "the open card redraws when its picture is ready"
    );
}

fn preview_sprite(
    scene: &gpui::Scene,
    scale: f32,
    preview: Bounds<Pixels>,
) -> Option<gpui::PolychromeSprite> {
    scene
        .polychrome_sprites
        .iter()
        .find(|sprite| {
            near(
                sprite.bounds.origin.x.0 / scale,
                f32::from(preview.origin.x),
            ) && near(
                sprite.bounds.size.width.0 / scale,
                f32::from(preview.size.width),
            )
        })
        .copied()
        .or_else(|| {
            scene
                .groups
                .iter()
                .find_map(|group| preview_sprite(&group.content.borrow(), scale, preview))
        })
}

fn check_picture_fills_the_rounded_preview(cx: &mut TestAppContext, glass: bool) {
    let browser = open_with_previews(cx);
    if glass {
        browser.visual(cx).composite_mac_glass(true);
        crate::look::note_liquid_glass_available(true);
    }
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.host.set_tab_picture(&tab, picture());
    rest_on(&browser, cx, &tab);
    let preview = browser
        .visual(cx)
        .debug_bounds(PREVIEW)
        .expect("the card shows the cached picture");
    let sprite = cx
        .in_window(browser.handle.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            preview_sprite(window.rendered_scene(), window.scale_factor(), preview)
        })
        .expect("the picture spans the preview from edge to edge");
    let radii = sprite.corner_radii;
    assert!(radii.top_left.0 > 0.0);
    for corner in [radii.top_right, radii.bottom_left, radii.bottom_right] {
        assert_eq!(corner, radii.top_left);
    }
}

#[gpui::test]
fn the_picture_fills_the_rounded_preview(cx: &mut TestAppContext) {
    check_picture_fills_the_rounded_preview(cx, false);
}

#[gpui::test]
fn the_picture_fills_the_rounded_preview_on_glass(cx: &mut TestAppContext) {
    check_picture_fills_the_rounded_preview(cx, true);
}

#[gpui::test]
fn the_active_tab_has_no_preview(cx: &mut TestAppContext) {
    let browser = open_with_previews(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.host.set_tab_picture(&tab, picture());
    rest_on(&browser, cx, &tab);
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_none());
}

#[gpui::test]
fn previews_are_off_until_chosen_and_never_ask_for_a_picture(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.host.set_tab_picture(&tab, picture());
    rest_on(&browser, cx, &tab);
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_none());
    assert!(!browser.host.wanted_saved_pictures().contains(&tab));
}

fn rest_on_strip(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    let selector: &'static str = Box::leak(format!("strip-tab:{}", tab.as_str()).into_boxed_str());
    let chip = browser.drawn(cx, selector);
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(chip.center(), None, Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_move(
        chip.center() + point(px(1.), px(0.)),
        None,
        Modifiers::none(),
    );
    for _ in 0..200 {
        visual.executor().advance_clock(Duration::from_millis(10));
        visual.run_until_parked();
        if visual.debug_bounds("strip-hover-card").is_some() {
            visual.executor().advance_clock(Duration::from_millis(400));
            visual.run_until_parked();
            return;
        }
    }
    panic!("the strip card shows once the pointer rests");
}

fn strip_with_previews(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = open_with_previews(cx);
    let first = browser.active();
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.act(cx, ardia_state::Action::ActivateTab { tab: first });
    browser.keys(cx, "shift-cmd-s");
    (browser, tab)
}

#[gpui::test]
fn the_strip_card_shows_the_picture_inside_the_card(cx: &mut TestAppContext) {
    let (browser, tab) = strip_with_previews(cx);
    browser.host.set_tab_picture(&tab, picture());
    rest_on_strip(&browser, cx, &tab);
    let mut visual = browser.visual(cx);
    let card = visual.debug_bounds("strip-hover-card").expect("card");
    let preview = visual
        .debug_bounds(PREVIEW)
        .expect("the strip card shows the cached picture");
    assert!(preview.left() > card.left() && preview.right() < card.right());
    assert!(preview.top() > card.top() && preview.bottom() < card.bottom());
}

#[gpui::test]
fn a_picture_that_arrives_late_appears_on_the_open_strip_card(cx: &mut TestAppContext) {
    let (browser, tab) = strip_with_previews(cx);
    rest_on_strip(&browser, cx, &tab);
    assert!(browser.host.wanted_saved_pictures().contains(&tab));
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_none());

    browser.host.set_tab_picture(&tab, picture());
    cx.run_until_parked();
    assert!(
        browser.visual(cx).debug_bounds(PREVIEW).is_some(),
        "the open strip card redraws when its picture is ready"
    );
}

#[gpui::test]
fn hovering_only_reads_saved_pictures(cx: &mut TestAppContext) {
    let browser = open_with_previews(cx);
    let tab = browser.new_tab(cx, "https://example.org/");
    browser.new_tab(cx, "https://example.net/");
    browser.host.set_tab_picture(&tab, picture());
    rest_on(&browser, cx, &tab);
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_some());
    assert!(!browser.host.wanted_pictures().contains(&tab));

    let (browser, tab) = strip_with_previews(cx);
    browser.host.set_tab_picture(&tab, picture());
    rest_on_strip(&browser, cx, &tab);
    assert!(browser.visual(cx).debug_bounds(PREVIEW).is_some());
    assert!(!browser.host.wanted_pictures().contains(&tab));
}

fn set(browser: &Browser, cx: &mut TestAppContext, patch: ardia_state::settings::SettingsPatch) {
    browser.act(
        cx,
        ardia_state::Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
}

#[gpui::test]
fn previews_save_pictures_in_every_switcher_view(cx: &mut TestAppContext) {
    for view in ["compactList", "none", "thumbnails"] {
        let browser = open_with_previews(cx);
        set(
            &browser,
            cx,
            ardia_state::settings::SettingsPatch::new().set("tabSwitcherView", view),
        );
        let tab = browser.new_tab(cx, "https://example.org/");
        cx.executor()
            .advance_clock(crate::sidebar::tab_switcher::PICTURE_SETTLE);
        cx.run_until_parked();
        assert!(browser.host.remembered_pictures().contains(&tab), "{view}");
    }
}

#[gpui::test]
fn previews_save_nothing_while_the_hover_menu_is_off(cx: &mut TestAppContext) {
    let browser = open_with_previews(cx);
    set(
        &browser,
        cx,
        ardia_state::settings::SettingsPatch::new()
            .set("tabSwitcherView", "none")
            .set("showTabHoverMenu", false),
    );
    browser.new_tab(cx, "https://example.org/");
    cx.executor()
        .advance_clock(crate::sidebar::tab_switcher::PICTURE_SETTLE);
    cx.run_until_parked();
    assert!(browser.host.remembered_pictures().is_empty());
}
