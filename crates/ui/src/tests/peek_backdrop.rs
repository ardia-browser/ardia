use engine::{PageHole, Rect};
use gpui::{ForeignWindowShade, TestAppContext};
use state::{Action, TabId};

use super::support::Browser;
use crate::content::peek_overlay::{SCRIM_DARK, SCRIM_LIGHT};
use crate::host::UiHost;
use crate::msg::Msg;

fn slotted(cx: &mut TestAppContext, shades: bool) -> Browser {
    let browser = Browser::open_with(cx, |host| host.enable_page_slots());
    cx.set_shades_foreign_windows(browser.handle.into(), shades);
    let visual = browser.visual(cx);
    visual.simulate_resize(gpui::size(gpui::px(1150.0), gpui::px(820.0)));
    visual.simulate_scale_factor_change(1.0);
    browser.redraw(cx);
    cx.run_until_parked();
    browser
}

fn open_peek(browser: &Browser, cx: &mut TestAppContext) -> (TabId, TabId) {
    let source = browser.active();
    let peek = browser
        .host
        .store()
        .dispatch(Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/article".into(),
            source: Some(source.clone()),
        })
        .expect("a peek")
        .tab
        .expect("a peek tab");
    cx.run_until_parked();
    browser.open_peek_fully(cx);
    browser.redraw(cx);
    cx.run_until_parked();
    (source, peek)
}

fn shades(browser: &Browser, cx: &mut TestAppContext) -> Vec<ForeignWindowShade> {
    browser.redraw(cx);
    cx.run_until_parked();
    browser.update(cx, |_, window, _| window.foreign_window_shades().to_vec())
}

fn page_of(browser: &Browser, tab: &TabId) -> Rect {
    browser
        .host
        .measured_page_slots()
        .into_iter()
        .find(|(slot, _)| slot == tab)
        .map(|(_, frame)| frame)
        .expect("the page is placed")
}

fn shades_page(shade: &ForeignWindowShade, page: Rect) -> bool {
    shade.bounds.origin.x.0 == page.x.round() as i32
        && shade.bounds.origin.y.0 == page.y.round() as i32
        && shade.bounds.size.width.0 == page.width.round() as i32
        && shade.bounds.size.height.0 == page.height.round() as i32
}

fn covers(hole: &PageHole, page: Rect) -> bool {
    hole.frame.x <= page.x + 1.0
        && hole.frame.y <= page.y + 1.0
        && hole.frame.x + hole.frame.width >= page.x + page.width - 1.0
        && hole.frame.y + hole.frame.height >= page.y + page.height - 1.0
}

fn card_bar_is_cut(browser: &Browser, cx: &mut TestAppContext, holes: &[PageHole]) -> bool {
    let card = browser.drawn(cx, "peek-card");
    let x = f64::from(f32::from(card.origin.x)) + 30.0;
    let y = f64::from(f32::from(card.origin.y)) + 12.0;
    holes.iter().any(|hole| {
        hole.frame.x <= x
            && hole.frame.y <= y
            && x < hole.frame.x + hole.frame.width
            && y < hole.frame.y + hole.frame.height
    })
}

fn wait_until_closed(browser: &Browser, cx: &mut TestAppContext, why: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while browser
        .state()
        .shown_peek(browser.window.as_str())
        .is_some()
    {
        assert!(std::time::Instant::now() < deadline, "{why}");
        std::thread::sleep(std::time::Duration::from_millis(8));
        browser.redraw(cx);
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_peek_shades_the_live_page_behind_it_instead_of_cutting_it_away(cx: &mut TestAppContext) {
    let browser = slotted(cx, true);
    let (source, peek) = open_peek(&browser, cx);
    let page = page_of(&browser, &source);
    let holes = browser.host.measured_page_holes_for(&source);
    assert!(
        holes.iter().all(|hole| !covers(hole, page)),
        "the scrim cut the whole page away, leaving the app's empty window under it: {holes:?}"
    );
    assert!(
        card_bar_is_cut(&browser, cx, &holes),
        "the Peek card draws over the shaded page: {holes:?}"
    );
    let shaded = shades(&browser, cx);
    let shade = shaded
        .iter()
        .find(|shade| shades_page(shade, page))
        .expect("the page behind the Peek is shaded where it sits");
    assert!(
        [SCRIM_LIGHT, SCRIM_DARK]
            .iter()
            .any(|scrim| (shade.opacity - scrim).abs() < 0.02),
        "the shade is as dark as the scrim: {}",
        shade.opacity
    );
    let peek_page = page_of(&browser, &peek);
    assert!(
        shaded.iter().all(|shade| !shades_page(shade, peek_page)),
        "the Peek's own page is never shaded: {shaded:?}"
    );
}

#[gpui::test]
fn closing_the_peek_lifts_the_shade_and_gives_the_page_back(cx: &mut TestAppContext) {
    let browser = slotted(cx, true);
    let (source, _) = open_peek(&browser, cx);
    assert!(!shades(&browser, cx).is_empty());
    let window = browser.window.clone();
    browser.update(cx, |view, window_ref, cx| {
        view.handle(Msg::Store(Action::ClosePeek { window }), window_ref, cx)
    });
    wait_until_closed(&browser, cx, "the Peek never finished closing");
    assert!(
        shades(&browser, cx).is_empty(),
        "the shade outlived the Peek"
    );
    assert!(browser.host.measured_page_holes_for(&source).is_empty());
}

#[gpui::test]
fn a_press_on_the_shaded_page_closes_the_peek(cx: &mut TestAppContext) {
    let browser = slotted(cx, true);
    let (source, _) = open_peek(&browser, cx);
    let page = page_of(&browser, &source);
    let card = browser.drawn(cx, "peek-card");
    let at = gpui::point(
        gpui::px(((page.x as f32) + f32::from(card.origin.x)) / 2.0),
        gpui::px(f32::from(card.origin.y) + f32::from(card.size.height) / 2.0),
    );
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::none());
    visual.simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::none());
    wait_until_closed(
        &browser,
        cx,
        "a press on the dimmed page left the Peek open",
    );
    assert_eq!(browser.active(), source);
}

#[gpui::test]
fn every_split_pane_behind_the_peek_is_shaded(cx: &mut TestAppContext) {
    let browser = slotted(cx, true);
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second-pane.test/");
    browser.split_tabs(
        cx,
        vec![first.clone(), second.clone()],
        state::model::Orientation::Horizontal,
    );
    browser.activate_tab(cx, &first);
    browser.redraw(cx);
    cx.run_until_parked();
    open_peek(&browser, cx);
    let shaded = shades(&browser, cx);
    for pane in [&first, &second] {
        let page = page_of(&browser, pane);
        assert!(
            shaded.iter().any(|shade| shades_page(shade, page)),
            "{pane} is left bright behind the Peek: {shaded:?}"
        );
    }
}

#[gpui::test]
fn a_platform_that_cannot_shade_keeps_the_live_page_instead_of_cutting_it_away(
    cx: &mut TestAppContext,
) {
    let browser = slotted(cx, false);
    let (source, _) = open_peek(&browser, cx);
    let page = page_of(&browser, &source);
    let holes = browser.host.measured_page_holes_for(&source);
    assert!(
        holes.iter().all(|hole| !covers(hole, page)),
        "without a shade the scrim cut the whole page away to black: {holes:?}"
    );
    assert!(
        card_bar_is_cut(&browser, cx, &holes),
        "the Peek card still draws over the live page: {holes:?}"
    );
    assert!(shades(&browser, cx).is_empty());
}

#[gpui::test]
fn pages_drawn_under_the_app_keep_the_scrim_drawn_over_them(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_peek(&browser, cx);
    assert!(browser.bounds(cx, "peek-scrim").is_some());
    assert!(shades(&browser, cx).is_empty());
}

#[gpui::test]
fn a_menu_casts_its_shadow_on_the_page_until_it_closes(cx: &mut TestAppContext) {
    let browser = slotted(cx, true);
    let page = page_of(&browser, &browser.active());
    assert!(shades(&browser, cx).is_empty());
    let open = |at: Option<gpui::Point<gpui::Pixels>>, cx: &mut TestAppContext| {
        browser.update(cx, |view, window, cx| {
            let menu = at.map(|at| (crate::msg::MenuTarget::App, at));
            view.handle(Msg::Menu(menu), window, cx)
        })
    };
    let at = gpui::point(
        gpui::px(page.x as f32 + 200.0),
        gpui::px(page.y as f32 + 40.0),
    );
    open(Some(at), cx);
    let shaded = shades(&browser, cx);
    let [shade] = shaded.as_slice() else {
        panic!("one shade for the one page: {shaded:?}");
    };
    assert!(shades_page(shade, page));
    assert_eq!(shade.opacity, 0.0, "the page itself isn't dimmed");
    let menu = browser.drawn(cx, "context-menu");
    assert!(!shade.shadows.is_empty(), "the menu's shadow: {shade:?}");
    for shadow in &shade.shadows {
        assert_eq!(shadow.caster.origin.x.0, f32::from(menu.left()) as i32);
        assert_eq!(shadow.caster.origin.y.0, f32::from(menu.top()) as i32);
        assert!(shadow.bounds.origin.y.0 > shadow.caster.origin.y.0);
        assert!(shadow.blur > 0.0 && shadow.color.a > 0.0);
    }
    open(None, cx);
    assert!(
        shades(&browser, cx).is_empty(),
        "the shadow outlived the menu"
    );
}

#[gpui::test]
fn only_windows_menus_use_the_two_softer_shadows(cx: &mut TestAppContext) {
    use state::platform::Platform;
    for (platform, blurs) in [
        (Platform::Windows, vec![3.5, 13.0]),
        (Platform::Mac, vec![theme::tokens::shadow::POPOVER.radius]),
        (Platform::Linux, vec![theme::tokens::shadow::POPOVER.radius]),
    ] {
        let _drawn = super::support::DrawnPlatform::on(cx, platform);
        let browser = slotted(cx, true);
        let page = page_of(&browser, &browser.active());
        let at = gpui::point(
            gpui::px(page.x as f32 + 200.0),
            gpui::px(page.y as f32 + 40.0),
        );
        browser.update(cx, |view, window, cx| {
            view.handle(
                Msg::Menu(Some((crate::msg::MenuTarget::App, at))),
                window,
                cx,
            )
        });
        let shaded = shades(&browser, cx);
        let drawn: Vec<f32> = shaded[0].shadows.iter().map(|shadow| shadow.blur).collect();
        assert_eq!(drawn, blurs, "{platform:?}");
        for shadow in &shaded[0].shadows {
            assert!(shadow.radius <= shadow.caster_radius, "{platform:?}");
        }
        browser.remove_window(cx);
    }
}

#[gpui::test]
fn a_menu_shadow_is_cut_off_and_faded_with_the_plugin_element_around_the_menu(
    cx: &mut TestAppContext,
) {
    use crate::chrome_slots::{Composition, Contribution, SlotId, register};
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    let browser = slotted(cx, true);
    let page = page_of(&browser, &browser.active());
    let at = gpui::point(
        gpui::px(page.x as f32 + 200.0),
        gpui::px(page.y as f32 + 40.0),
    );
    let toggle = |at: Option<gpui::Point<gpui::Pixels>>, cx: &mut TestAppContext| {
        browser.update(cx, |view, window, cx| {
            let menu = at.map(|at| (crate::msg::MenuTarget::App, at));
            view.handle(Msg::Menu(menu), window, cx)
        });
        shades(&browser, cx)
    };
    let stock = toggle(Some(at), cx)[0].shadows.clone();
    toggle(None, cx);
    for opacity in [0.5, 0.0] {
        let wrapper = cx.update(|cx| {
            register(
                Contribution::new(
                    "menu",
                    SlotId::MenusApp,
                    Composition::Wrap,
                    move |_, inner| {
                        gpui::div()
                            .h(gpui::px(60.0))
                            .overflow_hidden()
                            .opacity(opacity)
                            .children(inner)
                            .into_any_element()
                    },
                ),
                cx,
            )
        });
        let shaded = toggle(Some(at), cx);
        if opacity == 0.0 {
            assert!(shaded.is_empty(), "an invisible menu's shadow: {shaded:?}");
        } else {
            let menu = browser.drawn(cx, "context-menu");
            assert_eq!(shaded[0].shadows.len(), stock.len());
            for (shadow, stock) in shaded[0].shadows.iter().zip(&stock) {
                assert_eq!(shadow.mask.origin.y.0, f32::from(menu.top()) as i32);
                assert_eq!(shadow.mask.size.height.0, 60);
                assert!((shadow.color.a - stock.color.a * opacity).abs() < 0.001);
            }
        }
        toggle(None, cx);
        cx.update(|cx| assert!(wrapper.dispose(cx)));
    }
}

#[gpui::test]
fn a_menu_shadow_shrinks_with_the_plugin_element_around_the_menu(cx: &mut TestAppContext) {
    use crate::chrome_slots::{Composition, Contribution, SlotId, register};
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    let browser = slotted(cx, true);
    let source = browser.active();
    let page = page_of(&browser, &source);
    let at = gpui::point(
        gpui::px(page.x as f32 + 200.0),
        gpui::px(page.y as f32 + 40.0),
    );
    let drawn_at = |scale: (f32, f32), lowered: f32, cx: &mut TestAppContext| {
        let wrapper = cx.update(|cx| {
            register(
                Contribution::new(
                    "menu",
                    SlotId::MenusApp,
                    Composition::Wrap,
                    move |_, inner| {
                        gpui::div()
                            .h(gpui::px(60.0))
                            .overflow_hidden()
                            .scale_xy(scale.0, scale.1)
                            .child(
                                gpui::div()
                                    .relative()
                                    .top(gpui::px(lowered))
                                    .children(inner),
                            )
                            .into_any_element()
                    },
                ),
                cx,
            )
        });
        let toggle = |at: Option<gpui::Point<gpui::Pixels>>, cx: &mut TestAppContext| {
            browser.update(cx, |view, window, cx| {
                let menu = at.map(|at| (crate::msg::MenuTarget::App, at));
                view.handle(Msg::Menu(menu), window, cx)
            });
            shades(&browser, cx)
        };
        let shadows = toggle(Some(at), cx)[0].shadows.clone();
        let holes = browser.host.measured_page_holes_for(&source);
        toggle(None, cx);
        cx.update(|cx| assert!(wrapper.dispose(cx)));
        (shadows, holes)
    };
    let (whole, _) = drawn_at((1.0, 1.0), 0.0, cx);
    let (halved, holes) = drawn_at((0.5, 0.5), 0.0, cx);
    assert!(!halved.is_empty() && halved.len() == whole.len());
    let edge = |of: fn(&Rect) -> f64| holes.iter().map(move |hole| of(&hole.frame));
    let left = edge(|frame| frame.x).fold(f64::INFINITY, f64::min);
    let top = edge(|frame| frame.y).fold(f64::INFINITY, f64::min);
    let right = edge(|frame| frame.x + frame.width).fold(0.0, f64::max);
    let half = |halved: i32, whole: i32| (halved * 2 - whole).abs() <= 2;
    for (halved, whole) in halved.iter().zip(&whole) {
        assert_eq!(
            (
                halved.caster.left().0,
                halved.caster.top().0,
                halved.caster.right().0,
            ),
            (left as i32, top as i32, right as i32),
            "the shadow left its menu: {halved:?} {holes:?}"
        );
        for (halved, whole) in [
            (halved.caster, whole.caster),
            (halved.bounds, whole.bounds),
            (halved.mask, whole.mask),
        ] {
            assert!(half(halved.size.width.0, whole.size.width.0));
            assert!(half(halved.size.height.0, whole.size.height.0));
        }
        assert!(half(
            halved.bounds.origin.y.0 - halved.caster.origin.y.0,
            whole.bounds.origin.y.0 - whole.caster.origin.y.0,
        ));
        for (halved, whole) in [
            (halved.blur, whole.blur),
            (halved.radius, whole.radius),
            (halved.caster_radius, whole.caster_radius),
        ] {
            assert!((halved * 2.0 - whole).abs() < 0.01, "{halved} {whole}");
        }
    }
    let (squashed, _) = drawn_at((1.0, 0.5), 0.0, cx);
    assert_eq!(squashed.len(), whole.len());
    for (squashed, whole) in squashed.iter().zip(&whole) {
        assert!((squashed.radius * 2.0 - whole.radius).abs() < 0.01);
        assert!((squashed.blur * 2.0 - whole.blur).abs() < 0.01);
        assert_eq!(squashed.caster_radius, whole.caster_radius);
    }
    let (hidden, holes) = drawn_at((1.0, 1.0), 62.0, cx);
    assert!(holes.is_empty(), "the menu is cut away: {holes:?}");
    assert_eq!(hidden.len(), whole.len(), "its shadow still reaches back");
    for (hidden, whole) in hidden.iter().zip(&whole) {
        assert_eq!(hidden.mask, whole.mask);
        assert!(hidden.caster.top().0 > hidden.mask.bottom().0);
    }
}
