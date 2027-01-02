use gpui::{Corners, Hsla, TestAppContext};
use state::actions::PageUpdate;
use state::model::Orientation;
use state::settings::SettingsPatch;
use state::{Action, TabId};
use theme::RgbaColor;

use super::support::{Browser, FRAME, SteppedClock, handle_of, settle};
use crate::host::UiHost;

fn frameless(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser
        .host
        .set_window_corner(Some(crate::WindowCorner::same(26.0)));
    browser.patch(cx, SettingsPatch::new().set("pageFrame", 0));
    browser
}

fn mount(browser: &Browser, cx: &mut TestAppContext, tabs: &[&TabId]) {
    for (n, tab) in tabs.iter().enumerate() {
        browser
            .host
            .set_native_views((*tab).clone(), Some(handle_of(0x1000 * (n + 1))), None);
    }
    browser.redraw(cx);
}

fn page(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> [f32; 4] {
    let corners: Corners<gpui::Pixels> = browser
        .update(cx, |view, _, cx| view.natives.corners(tab, cx))
        .expect("the page is mounted");
    [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(f32::from)
}

fn card(browser: &Browser, cx: &mut TestAppContext) -> [f32; 4] {
    painted(browser, cx, "content-card", |fill| fill.l > 0.)
}

fn painted(
    browser: &Browser,
    cx: &mut TestAppContext,
    selector: &'static str,
    filled: impl Fn(Hsla) -> bool,
) -> [f32; 4] {
    let bounds = browser.drawn(cx, selector);
    let (quads, scale) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let near = |a: gpui::ScaledPixels, b: gpui::Pixels| (a.0 / scale - f32::from(b)).abs() < 0.5;
    let pieces: Vec<[f32; 4]> = quads
        .iter()
        .filter(|quad| {
            quad.background.as_solid().is_some_and(&filled)
                && near(quad.bounds.origin.x, bounds.origin.x)
                && near(quad.bounds.size.width, bounds.size.width)
                && near(quad.bounds.size.height, bounds.size.height)
        })
        .map(|quad| {
            let r = quad.corner_radii;
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|radius| radius.0 / scale)
        })
        .collect();
    assert!(!pieces.is_empty(), "{selector} paints its fill");
    std::array::from_fn(|corner| pieces.iter().map(|piece| piece[corner]).fold(0., f32::max))
}

fn tint_site(browser: &Browser, cx: &mut TestAppContext, tab: &TabId, tint: RgbaColor) {
    browser.update_page(
        cx,
        tab,
        PageUpdate {
            theme_color: Some(Some(tint)),
            ..PageUpdate::default()
        },
    );
}

fn toolbar_bands(browser: &Browser, cx: &mut TestAppContext, tint: RgbaColor) -> Vec<[f32; 4]> {
    browser.redraw(cx);
    let height = theme::layout::toolbar::themed_row(false).height;
    let tint = crate::primitives::theme_bridge::hsla(tint);
    let (quads, scale) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let mut bands: Vec<(gpui::Bounds<gpui::ScaledPixels>, [f32; 4], f32)> = Vec::new();
    for quad in quads {
        if quad.background.as_solid() != Some(tint) {
            continue;
        }
        let r = quad.corner_radii;
        let piece = [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|r| r.0 / scale);
        let shown = quad.bounds.intersect(&quad.content_mask.bounds).bottom() - quad.bounds.top();
        match bands.iter_mut().find(|(at, _, _)| *at == quad.bounds) {
            Some((_, corners, tall)) => {
                *corners = std::array::from_fn(|corner| corners[corner].max(piece[corner]));
                *tall = tall.max(shown.0 / scale);
            }
            None => bands.push((quad.bounds, piece, shown.0 / scale)),
        }
    }
    bands.sort_by(|(a, _, _), (b, _, _)| {
        (a.top().0, a.left().0)
            .partial_cmp(&(b.top().0, b.left().0))
            .expect("finite bounds")
    });
    for (at, _, tall) in &bands {
        assert!((tall - height).abs() < 0.5, "{at:?} shows {tall} pt");
    }
    bands.into_iter().map(|(_, corners, _)| corners).collect()
}

fn assert_continuous(got: [f32; 4], expected: [f32; 4], context: &str) {
    let want = expected.map(|r| r * gpui::BorderStyle::CONTINUOUS_EXTENT);
    assert!(
        got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02),
        "{context}: got {got:?}, expected {want:?}"
    );
}

#[gpui::test]
fn the_page_curves_beside_the_docked_sidebar_and_stays_square_once_it_hides(
    cx: &mut TestAppContext,
) {
    let browser = frameless(cx);
    let tab = browser.active();
    for (side, under_toolbar, whole_card) in [
        ("left", [0., 0., 0., 26.], [26., 0., 0., 26.]),
        ("right", [0., 0., 26., 0.], [0., 26., 26., 0.]),
    ] {
        let set = |cx: &mut TestAppContext, address: &str, rounded: bool| {
            browser.patch(
                cx,
                SettingsPatch::new()
                    .set("sidebarSide", side)
                    .set("addressBar", address)
                    .set("roundedCorners", rounded),
            );
            mount(&browser, cx, &[&tab]);
            (page(&browser, cx, &tab), card(&browser, cx))
        };
        let (p, c) = set(cx, "toolbar", false);
        assert_eq!(p, [0.; 4], "{side}: off");
        assert_continuous(c, [0.; 4], &format!("{side}: off"));
        let (p, c) = set(cx, "toolbar", true);
        assert_eq!(p, under_toolbar, "{side}: on");
        assert_continuous(c, whole_card, &format!("{side}: on"));
        let (p, c) = set(cx, "sidebar", true);
        assert_eq!(
            p, whole_card,
            "{side}: with the address bar in the sidebar the page is the whole card"
        );
        assert_continuous(c, whole_card, &format!("{side}: sidebar address bar"));
        browser.toggle_sidebar(cx);
        settle(&browser, cx);
        assert_eq!(page(&browser, cx, &tab), [0.; 4], "{side}: hidden");
        assert_continuous(card(&browser, cx), [0.; 4], &format!("{side}: hidden"));
        browser.toggle_sidebar(cx);
        settle(&browser, cx);
    }
}

#[gpui::test]
fn the_dimming_behind_a_peek_curves_with_the_page(cx: &mut TestAppContext) {
    let browser = frameless(cx);
    browser
        .host
        .store()
        .dispatch(Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/article".into(),
            source: Some(browser.active()),
        })
        .expect("a peek");
    cx.run_until_parked();
    browser.open_peek_fully(cx);
    for (rounded, expected) in [(false, [0.; 4]), (true, [26., 0., 0., 26.])] {
        browser.patch(cx, SettingsPatch::new().set("roundedCorners", rounded));
        browser.redraw(cx);
        let dimming = painted(&browser, cx, "peek-scrim", |fill| {
            fill.l == 0. && fill.a > 0.
        });
        assert_continuous(dimming, expected, &format!("rounded: {rounded}"));
    }
}

#[gpui::test]
fn only_the_split_pane_against_the_sidebar_curves(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.patch(cx, SettingsPatch::new().set("roundedCorners", true));
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let first = browser.new_tab(cx, "https://first.example");
        let second = browser.new_tab(cx, "https://second.example");
        browser.split_tabs(cx, vec![first.clone(), second.clone()], orientation);
        browser.settle_split_motion(cx);
        mount(&browser, cx, &[&first, &second]);
        let curved = [0., 0., 0., 26.];
        let expected = match orientation {
            Orientation::Horizontal => (curved, [0.; 4]),
            Orientation::Vertical => ([0.; 4], curved),
        };
        assert_eq!(
            (page(&browser, cx, &first), page(&browser, cx, &second)),
            expected,
            "{orientation:?}"
        );
    }
}

#[gpui::test]
fn the_site_color_band_rounds_only_the_corners_that_touch_the_card(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    let tint = RgbaColor::hex(0x101820);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("addressBar", "toolbar")
            .set("extendWebsiteColor", true),
    );
    tint_site(&browser, cx, &browser.active(), tint);
    browser.settle_split_motion(cx);
    for (rounded, expected) in [(false, [0.; 4]), (true, [26., 0., 0., 0.])] {
        browser.patch(cx, SettingsPatch::new().set("roundedCorners", rounded));
        let bands = toolbar_bands(&browser, cx, tint);
        assert_eq!(bands.len(), 1, "rounded: {rounded}");
        assert_continuous(bands[0], expected, &format!("rounded: {rounded}"));
    }
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let first = browser.new_tab(cx, "https://first.example");
        let second = browser.new_tab(cx, "https://second.example");
        browser.split_tabs(cx, vec![first.clone(), second.clone()], orientation);
        for tab in [&first, &second] {
            tint_site(&browser, cx, tab, tint);
        }
        browser.settle_split_motion(cx);
        let bands = toolbar_bands(&browser, cx, tint);
        assert_eq!(bands.len(), 2, "{orientation:?}");
        assert_continuous(
            bands[0],
            [26., 0., 0., 0.],
            &format!("{orientation:?}: band 0"),
        );
        assert_continuous(bands[1], [0.; 4], &format!("{orientation:?}: band 1"));
    }
}

#[cfg(any(debug_assertions, feature = "preview"))]
#[gpui::test]
fn the_gallery_takes_only_its_own_split_corners(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.patch(cx, SettingsPatch::new().set("roundedCorners", true));
    let first = browser.active();
    let gallery = browser.new_tab(cx, "ardia://design-system");
    browser.split_tabs(cx, vec![first, gallery], Orientation::Horizontal);
    browser.settle_split_motion(cx);
    for (side, expected) in [("left", [0.; 4]), ("right", [0., 0., 26., 0.])] {
        browser.patch(cx, SettingsPatch::new().set("sidebarSide", side));
        browser.redraw(cx);
        assert_eq!(
            painted(&browser, cx, "component-gallery", |_| true),
            expected
        );
    }
}

#[gpui::test]
fn viewless_slots_scale_only_the_corners_exposed_by_each_pane(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.host.enable_viewless_page_slots();
    let first = browser.new_tab(cx, "https://first.example");
    let second = browser.new_tab(cx, "https://second.example");
    browser.split_tabs(
        cx,
        vec![first.clone(), second.clone()],
        Orientation::Horizontal,
    );
    browser.settle_split_motion(cx);
    gpui::VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_scale_factor_change(2.0);
    for (side, rounded, left, right) in [
        ("left", false, [0.; 4], [0.; 4]),
        ("left", true, [52., 0., 0., 52.], [0.; 4]),
        ("right", true, [0.; 4], [0., 52., 52., 0.]),
    ] {
        browser.patch(
            cx,
            SettingsPatch::new()
                .set("addressBar", "sidebar")
                .set("sidebarSide", side)
                .set("roundedCorners", rounded),
        );
        browser.redraw(cx);
        assert_eq!(browser.host.measured_slot(&first).unwrap().radii, left);
        assert_eq!(browser.host.measured_slot(&second).unwrap().radii, right);
    }
}

#[gpui::test]
fn a_loading_placeholder_clips_the_progress_bar_at_the_page_corner(cx: &mut TestAppContext) {
    let browser = frameless(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("roundedCorners", true)
            .set("addressBar", "sidebar"),
    );
    let page = browser.new_tab(cx, "https://loading.example");
    browser.update_page(
        cx,
        &page,
        PageUpdate {
            loading: Some(true),
            progress: Some(0.5),
            ..PageUpdate::default()
        },
    );
    browser.redraw(cx);
    let bounds = browser.drawn(cx, "web-placeholder");
    browser.update(cx, |_, window, _| {
        let scene = window.rendered_scene();
        let scale = window.scale_factor();
        let card = bounds.scale(scale);
        assert!(scene.polychrome_sprites.iter().any(|sprite| {
            sprite.bounds == card
                && sprite.corner_radii.top_left.0 == 26.0 * scale
                && gpui::rounded_clip_group(scene, sprite.tile.texture_id)
                    .and_then(|group| group.content.scene())
                    .is_some_and(|clip| {
                        clip.quads.iter().any(|quad| {
                            quad.bounds.origin == card.origin
                                && quad.bounds.size.height.0 == 2.0 * scale
                                && (quad.bounds.size.width.0 - card.size.width.0 * 0.5).abs() <= 1.0
                        })
                    })
        }));
    });
}

#[gpui::test]
fn plugin_roots_clip_full_bleed_fills_to_the_exposed_page_corners(cx: &mut TestAppContext) {
    use crate::chrome_slots::{self, Composition, Contribution, SlotId};
    use gpui::{div, prelude::*};

    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    let fill = crate::primitives::theme_bridge::hsla(RgbaColor::hex(0x13579b));
    for (slot, url) in [
        (SlotId::ContentRoot, "file:///sample.pdf"),
        (SlotId::NewTabRoot, "ardia://newtab"),
        (SlotId::PageRoot, "ardia://plugin/reader/open"),
    ] {
        let tab = browser.new_tab(cx, url);
        let key = if slot == SlotId::PageRoot {
            "reader/open".to_owned()
        } else {
            tab.to_string()
        };
        let handle = cx.update(|cx| {
            chrome_slots::register(
                Contribution::new("reader", slot, Composition::Replace, move |_, _| {
                    div().size_full().bg(fill).into_any_element()
                })
                .for_key(key),
                cx,
            )
        });
        for (side, address, expected) in [
            ("left", "sidebar", [26., 0., 0., 26.]),
            ("right", "toolbar", [0., 0., 26., 0.]),
        ] {
            browser.patch(
                cx,
                SettingsPatch::new()
                    .set("roundedCorners", true)
                    .set("sidebarSide", side)
                    .set("addressBar", address),
            );
            settle(&browser, cx);
            let page = browser.drawn(cx, "page");
            browser.update(cx, |_, window, _| {
                let scene = window.rendered_scene();
                let scale = window.scale_factor();
                let bounds = page.scale(scale);
                assert!(
                    scene.polychrome_sprites.iter().any(|sprite| {
                        let r = sprite.corner_radii;
                        sprite.bounds == bounds
                            && [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
                                .map(|r| r.0 / scale)
                                == expected
                            && gpui::rounded_clip_group(scene, sprite.tile.texture_id)
                                .and_then(|group| group.content.scene())
                                .is_some_and(|clip| {
                                    clip.quads.iter().any(|quad| {
                                        quad.bounds == bounds
                                            && quad.background.as_solid() == Some(fill)
                                    })
                                })
                    }),
                    "{slot:?} with the address bar in the {address}"
                );
            });
        }
        cx.update(|cx| assert!(handle.dispose(cx)));
    }
}

#[gpui::test]
fn a_viewport_takes_the_pane_corners_only_where_it_reaches_them(cx: &mut TestAppContext) {
    use crate::chrome_slots::{self, Composition, Contribution, SlotId};
    use crate::window::viewports::tab_viewport;
    use gpui::{div, prelude::*, px};

    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("roundedCorners", true)
            .set("sidebarSide", "left")
            .set("addressBar", "sidebar"),
    );
    let docked = browser.new_tab(cx, "https://docked.example/");
    let host = browser.new_tab(cx, "https://host.example/");
    mount(&browser, cx, &[&docked, &host]);
    settle(&browser, cx);
    for (name, insets, radius, expected) in [
        ("edge to edge", [0., 0.], None, [26., 0., 0., 26.]),
        ("inset", [40., 40.], Some(0.), [0., 0., 0., 0.]),
        (
            "inset with its own corners",
            [40., 40.],
            Some(8.),
            [8., 8., 8., 8.],
        ),
        ("below a header", [40., 0.], Some(0.), [0., 0., 0., 26.]),
    ] {
        let shown = docked.clone();
        let handle = cx.update(|cx| {
            chrome_slots::register(
                Contribution::new(
                    "reader",
                    SlotId::ContentRoot,
                    Composition::Replace,
                    move |_, _| {
                        let page = tab_viewport(shown.clone());
                        let page = match radius {
                            Some(radius) => page.radius(radius),
                            None => page,
                        };
                        div()
                            .size_full()
                            .pt(px(insets[0]))
                            .pb(px(insets[1]))
                            .px(px(insets[1]))
                            .child(page)
                            .into_any_element()
                    },
                )
                .for_key(host.to_string()),
                cx,
            )
        });
        browser.redraw(cx);
        for _ in 0..8 {
            crate::tests::ambient_frames::step(&browser, cx, FRAME);
        }
        let report = browser.update(cx, |_, window, _| {
            crate::window::viewports::report(window.window_handle().window_id())
        });
        assert_eq!(report.live, std::slice::from_ref(&docked), "{name}");
        assert_eq!(page(&browser, cx, &docked), expected, "{name}");
        cx.update(|cx| assert!(handle.dispose(cx)));
        settle(&browser, cx);
    }
}

#[gpui::test]
fn a_mounted_viewport_gets_its_new_corners_without_another_reason_to_draw(cx: &mut TestAppContext) {
    use crate::chrome_slots::{self, Composition, Contribution, SlotId};
    use crate::window::viewports::tab_viewport;
    use gpui::{div, prelude::*, px};

    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("roundedCorners", true)
            .set("sidebarSide", "left")
            .set("addressBar", "sidebar"),
    );
    let docked = browser.new_tab(cx, "https://docked.example/");
    let host = browser.new_tab(cx, "https://host.example/");
    mount(&browser, cx, &[&docked, &host]);
    let inset = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let (shown, drawn) = (docked.clone(), inset.clone());
    let handle = cx.update(|cx| {
        chrome_slots::register(
            Contribution::new(
                "reader",
                SlotId::ContentRoot,
                Composition::Replace,
                move |_, _| {
                    let inset = drawn.load(std::sync::atomic::Ordering::Relaxed);
                    div()
                        .size_full()
                        .p(px(inset as f32))
                        .child(tab_viewport(shown.clone()))
                        .into_any_element()
                },
            )
            .for_key(host.to_string()),
            cx,
        )
    });
    settle(&browser, cx);
    for (width, expected) in [
        (40, [0., 0., 0., 0.]),
        (0, [26., 0., 0., 26.]),
        (40, [0., 0., 0., 0.]),
    ] {
        inset.store(width, std::sync::atomic::Ordering::Relaxed);
        browser.redraw(cx);
        for _ in 0..8 {
            crate::tests::ambient_frames::step(&browser, cx, FRAME);
        }
        assert_eq!(page(&browser, cx, &docked), expected, "inset by {width}");
    }
    cx.update(|cx| assert!(handle.dispose(cx)));
}
