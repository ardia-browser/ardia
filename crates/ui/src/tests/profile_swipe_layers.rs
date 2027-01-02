use std::time::Duration;

use gpui::{LayerMotion, LayerSlide, Modifiers, ScrollPhase, TestAppContext};
use state::Action;
use state::settings::SettingsPatch;

use super::support::{Browser, MacGlass, SteppedClock, swipe_event};
use crate::host::UiHost as _;
use crate::sidebar::{motion_clock, pager};

const FRAMES_RECORDING_AFTER_A_SWITCH: usize = 2;

fn two_pages_of_tiles(cx: &mut TestAppContext, layers: bool) -> Browser {
    let browser = Browser::open(cx);
    browser.visual(cx).composite_mac_glass(true);
    browser.visual(cx).set_supports_layer_motion(layers);
    crate::look::note_liquid_glass_available(true);
    let home = browser.profile();
    browser.create_profile(cx, "Work", None);
    let order = browser.state().profile_order.clone();
    for profile in order.iter().rev() {
        browser.switch_profile(cx, profile);
        for index in 0..3 {
            let tab = browser.new_tab(cx, &format!("https://{profile}{index}.example/"));
            let pin = Some(state::model::TabPin::TILE);
            browser.act(cx, Action::SetPin { tab, pin });
        }
        browser.new_tab(cx, "https://page.example/");
    }
    browser.patch(cx, SettingsPatch::new().set("glassTintAmount", 0.5));
    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);
    browser
}

fn slides(browser: &Browser, cx: &mut TestAppContext) -> Vec<LayerSlide> {
    browser.update(cx, |_, window, _| {
        let layers = window.rendered_scene().composited_groups().into_iter();
        layers.filter_map(|layer| layer.slide).collect()
    })
}

fn tiles(browser: &Browser, cx: &mut TestAppContext) -> Vec<(u64, f32)> {
    browser.update(cx, |_, window, _| {
        let regions = window.rendered_scene().liquid_glass_regions.iter();
        let tiles = regions.filter_map(|tile| Some((tile.group_id?, tile.bounds.left().0)));
        tiles.collect()
    })
}

fn swipe(browser: &Browser, cx: &mut TestAppContext, dx: f32, phase: ScrollPhase) {
    let at = browser.drawn(cx, "sidebar").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(swipe_event(at, dx, phase));
    cx.run_until_parked();
    browser.redraw(cx);
}

fn position(browser: &Browser) -> f32 {
    let now = motion_clock::now();
    pager::with_pager(browser.window.as_str(), |pager| pager.position(now))
}

#[gpui::test]
fn a_swipe_moves_each_page_and_its_glass_in_a_layer_that_rests(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    let first = slides(&browser, cx);
    assert_eq!(first.len(), 2, "both pages slide in layers of their own");
    let resting = tiles(&browser, cx);
    assert!(resting.len() >= 6, "{resting:?}");
    swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    let second = slides(&browser, cx);
    assert_eq!(tiles(&browser, cx), resting, "only the layers move");
    for (slot, (before, after)) in first.iter().zip(&second).enumerate() {
        assert!(after.glass.is_some());
        assert_eq!((before.page, before.clip), (after.page, after.clip));
        assert!(after.offset < before.offset);
        let expected = (slot as f32 - position(&browser)) * after.clip.size.width.0;
        assert!((after.offset.0 - expected).abs() < 0.5, "page {slot}");
    }
}

#[gpui::test]
fn pages_slide_in_layers_in_every_style_and_address_bar_place(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for style in ["glass", "classic"] {
        for address in ["sidebar", "toolbar"] {
            let browser = two_pages_of_tiles(cx, true);
            if style == "classic" {
                browser.visual(cx).composite_mac_glass(false);
                browser.visual(cx).set_composites_visual_effects(false);
            }
            let look = SettingsPatch::new().set("interfaceStyle", style);
            browser.patch(cx, look.set("addressBar", address));
            browser.settle_rows(cx);
            swipe(&browser, cx, 0.0, ScrollPhase::Began);
            for _ in 0..4 {
                swipe(&browser, cx, -40.0, ScrollPhase::Changed);
            }
            let layers = slides(&browser, cx);
            assert_eq!(layers.len(), 2, "{style}, address bar in the {address}");
            let glass = layers.iter().all(|layer| layer.glass.is_some());
            assert_eq!(
                glass,
                style == "glass",
                "{style}, address bar in the {address}"
            );
        }
    }
}

#[gpui::test]
fn a_released_swipe_plays_the_pagers_own_curve_and_ends_without_layers(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..6 {
        swipe(&browser, cx, -50.0, ScrollPhase::Changed);
    }
    swipe(&browser, cx, 0.0, ScrollPhase::Ended);
    let id = browser.window.as_str();
    assert!(pager::settling(id));
    assert_eq!(
        slides(&browser, cx).len(),
        2,
        "recorded anew, still in layers"
    );
    let order = browser.state().profile_order.clone();
    let page = pager::layers::layer(id, &order[1], 1, 300.0);
    assert!(matches!(page.motion, LayerMotion::Animating(_)));
    for _ in 0..40 {
        let now = motion_clock::now();
        let drift = page.motion.offset(now) - (1.0 - position(&browser)) * 300.0;
        assert!(drift.abs() < 0.2, "{drift} pt off the pager");
        motion_clock::advance(Duration::from_micros(8_333));
    }
    browser.settle_rows(cx);
    browser.redraw(cx);
    assert!(
        slides(&browser, cx).is_empty(),
        "a page at rest is plain paint"
    );
}

#[gpui::test]
fn a_window_without_layer_motion_still_slides_its_pages(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, false);
    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert!(slides(&browser, cx).is_empty());
    let before = tiles(&browser, cx);
    swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    assert_ne!(
        tiles(&browser, cx),
        before,
        "the tiles are painted where they are"
    );
}

#[gpui::test]
fn a_settle_played_by_the_compositor_redraws_only_the_dots(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let tick = Duration::from_micros(8_333);
    for layers in [true, false] {
        let browser = two_pages_of_tiles(cx, layers);
        swipe(&browser, cx, 0.0, ScrollPhase::Began);
        for _ in 0..6 {
            swipe(&browser, cx, -50.0, ScrollPhase::Changed);
        }
        swipe(&browser, cx, 0.0, ScrollPhase::Ended);
        browser.redraw(cx);
        let id = browser.window.as_str();
        let counts = |cx: &mut TestAppContext| {
            browser.update(cx, |view, _, cx| view.pane_render_counts(cx)[0])
        };
        let (mut panes, mut dots, mut frames) = (Vec::new(), 0, 0);
        let mut last = counts(cx);
        for _ in 0..16 {
            motion_clock::advance(tick);
            cx.executor().advance_clock(tick);
            cx.simulate_display_frame(browser.handle.into());
            cx.run_until_parked();
            let now = counts(cx);
            if pager::shown_position(id).is_some_and(|at| (at - 1.0).abs() > 0.001) {
                frames += 1;
                panes.push(now.0 - last.0);
                dots += now.1 - last.1;
            }
            last = now;
        }
        assert!(frames >= 8, "{frames} frames of settling");
        if layers {
            let steady = &panes[FRAMES_RECORDING_AFTER_A_SWITCH..];
            assert!(
                steady.iter().all(|&drawn| drawn == 0),
                "sidebar redraws per frame: {panes:?}"
            );
            assert!(dots >= frames - 1, "{dots} dot redraws in {frames} frames");
        } else {
            let drawn = panes.iter().filter(|&&drawn| drawn > 0).count() as u64;
            assert!(drawn >= frames - 1, "sidebar redraws per frame: {panes:?}");
        }
        for _ in 0..40 {
            motion_clock::advance(tick);
            cx.executor().advance_clock(tick);
            cx.simulate_display_frame(browser.handle.into());
            cx.run_until_parked();
        }
        assert!(!pager::active(id), "the slide ends by itself");
        assert_eq!(position(&browser), 1.0);
        assert!(
            slides(&browser, cx).is_empty(),
            "and leaves no layer behind"
        );
    }
}

fn frame(browser: &Browser, cx: &mut TestAppContext) -> u64 {
    let tick = Duration::from_micros(8_333);
    let drawn = |cx: &mut TestAppContext| {
        browser.update(cx, |view, _, cx| view.pane_render_counts(cx)[0].0)
    };
    let before = drawn(cx);
    motion_clock::advance(tick);
    cx.executor().advance_clock(tick);
    cx.simulate_display_frame(browser.handle.into());
    cx.run_until_parked();
    drawn(cx) - before
}

#[gpui::test]
fn a_layer_withdrawn_during_a_settle_gives_the_slide_back_to_the_sidebar(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..6 {
        swipe(&browser, cx, -50.0, ScrollPhase::Changed);
    }
    swipe(&browser, cx, 0.0, ScrollPhase::Ended);
    let id = browser.window.as_str();
    let played: Vec<u64> = (0..5).map(|_| frame(&browser, cx)).collect();
    assert_eq!(played[FRAMES_RECORDING_AFTER_A_SWITCH..], [0, 0, 0]);
    browser.visual(cx).withhold_layer_drawables();
    let resumed: Vec<u64> = (0..8).map(|_| frame(&browser, cx)).collect();
    assert!(pager::settling(id), "the slide outlasts these frames");
    assert!(resumed[3..].iter().all(|&drawn| drawn > 0), "{resumed:?}");
    for _ in 0..40 {
        frame(&browser, cx);
    }
    assert!(!pager::active(id));
    assert!(slides(&browser, cx).is_empty());
}

struct DummySlotView;

impl gpui::Render for DummySlotView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::Styled as _;
        gpui::div().w_full().h(gpui::px(30.0))
    }
}

#[gpui::test]
fn a_keyed_tab_row_slot_inside_a_collapsed_group_keeps_swipe_layers(cx: &mut TestAppContext) {
    use gpui::AppContext as _;
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    let home = browser.profile();
    let work = browser.state().profile_order[1].clone();
    browser.switch_profile(cx, &work);
    let more_tab = browser.new_tab(cx, "http://127.0.0.1:9999/__ardia/more");
    let other_tab = browser.new_tab(cx, "http://127.0.0.1:9999/other");
    browser.act(
        cx,
        Action::SetPin {
            tab: more_tab.clone(),
            pin: Some(state::model::TabPin::Row),
        },
    );
    browser.act(
        cx,
        Action::SetPin {
            tab: other_tab.clone(),
            pin: Some(state::model::TabPin::Row),
        },
    );
    browser.act(
        cx,
        Action::CreateGroup {
            tabs: vec![other_tab, more_tab.clone()],
            name: "Settled".into(),
        },
    );
    let group_id = browser
        .state()
        .sidebar_group_of(more_tab.as_str())
        .expect("group created")
        .id
        .clone();
    browser.act(
        cx,
        Action::UpdateGroup {
            group: group_id,
            patch: state::GroupPatch {
                collapsed: Some(true),
                ..Default::default()
            },
        },
    );
    let active_on_work = browser.new_tab(cx, "https://active.example/");
    browser.activate_tab(cx, &active_on_work);

    let slot_view = cx.update(|cx| cx.new(|_| DummySlotView));
    let handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                slot_view.into(),
            )
            .for_key(more_tab.as_str().to_owned()),
            cx,
        )
    });

    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);

    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert_eq!(
        slides(&browser, cx).len(),
        2,
        "a keyed SidebarTabRow hidden inside a collapsed group must keep both pages composited in swipe layers"
    );
    cx.update(|cx| handle.dispose(cx));
    browser.remove_window(cx);

    let expanded = two_pages_of_tiles(cx, true);
    let home = expanded.profile();
    expanded.create_profile(cx, "Other", None);
    let order = expanded.state().profile_order.clone();
    let other = order[2].clone();
    expanded.switch_profile(cx, &other);
    let more_tab = expanded.new_tab(cx, "http://127.0.0.1:9999/__ardia/more");
    let other_tab = expanded.new_tab(cx, "http://127.0.0.1:9999/other");
    expanded.act(
        cx,
        Action::SetPin {
            tab: more_tab.clone(),
            pin: Some(state::model::TabPin::Row),
        },
    );
    expanded.act(
        cx,
        Action::SetPin {
            tab: other_tab.clone(),
            pin: Some(state::model::TabPin::Row),
        },
    );
    expanded.act(
        cx,
        Action::CreateGroup {
            tabs: vec![other_tab, more_tab.clone()],
            name: "Settled".into(),
        },
    );
    let active_on_other = expanded.new_tab(cx, "https://active.example/");
    expanded.activate_tab(cx, &active_on_other);

    let slot_view = cx.update(|cx| cx.new(|_| DummySlotView));
    let handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                slot_view.into(),
            )
            .for_key(more_tab.as_str().to_owned()),
            cx,
        )
    });

    expanded.switch_profile(cx, &home);
    expanded.settle_rows(cx);
    expanded.redraw(cx);

    swipe(&expanded, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&expanded, cx, -40.0, ScrollPhase::Changed);
    }
    assert_eq!(
        slides(&expanded, cx).len(),
        2,
        "an expanded group with a keyed SidebarTabRow on another profile still keeps unaffected profiles composited in swipe layers"
    );

    cx.update(|cx| handle.dispose(cx));
    expanded.remove_window(cx);
}

#[gpui::test]
fn a_folded_pinned_section_requires_live_render_for_a_retained_keyed_row_in_a_collapsed_group(
    cx: &mut TestAppContext,
) {
    use gpui::AppContext as _;
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    let home = browser.profile();
    let work = browser.state().profile_order[1].clone();
    browser.switch_profile(cx, &work);

    let older_tab = browser.new_tab(cx, "https://older.example/");
    let kept_tab = browser.new_tab(cx, "https://kept.example/");
    for tab in [&older_tab, &kept_tab] {
        browser.set_pin(cx, tab, Some(state::model::TabPin::Row));
    }
    browser.act(
        cx,
        Action::CreateGroup {
            tabs: vec![older_tab.clone(), kept_tab.clone()],
            name: "Pinned Group".into(),
        },
    );
    let group_id = browser
        .state()
        .sidebar_group_of(kept_tab.as_str())
        .expect("group created")
        .id
        .clone();
    let active_on_work = browser.new_tab(cx, "https://active-unpinned.example/");
    let base_time = browser
        .state()
        .tabs
        .values()
        .map(|tab| tab.last_active_at)
        .max()
        .unwrap_or(0);
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: older_tab.clone(),
            },
            base_time + 1_000,
        )
        .expect("activate older");
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: kept_tab.clone(),
            },
            base_time + 2_000,
        )
        .expect("activate kept");
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: active_on_work,
            },
            base_time + 3_000,
        )
        .expect("activate unpinned");
    cx.run_until_parked();
    browser.act(
        cx,
        Action::UpdateGroup {
            group: group_id.clone(),
            patch: state::GroupPatch {
                collapsed: Some(true),
                shown_tab_ids: Some(Vec::new()),
                ..Default::default()
            },
        },
    );
    assert!(
        browser.state().groups[&group_id].shown_tab_ids.is_none(),
        "kept_tab must not be in shown_tab_ids so visibility comes solely from with_folded_pin_kept"
    );
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: work.clone(),
            patch: state::ProfilePatch {
                pinned_collapsed: Some(true),
                ..Default::default()
            },
        },
    );

    let slot_view = cx.update(|cx| cx.new(|_| DummySlotView));
    let handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                slot_view.into(),
            )
            .for_key(kept_tab.as_str().to_owned()),
            cx,
        )
    });

    browser.settle_rows(cx);
    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);

    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert!(
        slides(&browser, cx).is_empty(),
        "the folded pinned section keeps kept_tab visible inside its collapsed group so the work page must render live"
    );
    swipe(&browser, cx, 0.0, ScrollPhase::Ended);
    browser.settle_rows(cx);

    browser.switch_profile(cx, &work);
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: work,
            patch: state::ProfilePatch {
                pinned_collapsed: Some(false),
                ..Default::default()
            },
        },
    );
    browser.settle_rows(cx);
    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);

    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert_eq!(
        slides(&browser, cx).len(),
        2,
        "once unfolded, kept_tab is hidden inside the collapsed group again and both pages composite in swipe layers"
    );

    cx.update(|cx| handle.dispose(cx));
    browser.remove_window(cx);
}

#[gpui::test]
fn a_folded_pinned_section_keeps_swipe_layers_for_keyed_slots_in_hidden_pinned_entries(
    cx: &mut TestAppContext,
) {
    use crate::sidebar::live_folders::rows::fixtures::{folder, pr};
    use crate::sidebar::live_folders::rows::{FetchState, FolderData, FolderKind, Section, Status};
    use gpui::AppContext as _;

    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    let home = browser.profile();
    let work = browser.state().profile_order[1].clone();
    browser.switch_profile(cx, &work);

    let hidden_tab = browser.new_tab(cx, "https://hidden-pin.example/");
    browser.set_pin(cx, &hidden_tab, Some(state::model::TabPin::Row));
    browser.act(
        cx,
        Action::CreateGroup {
            tabs: vec![hidden_tab.clone()],
            name: "Hidden Group".into(),
        },
    );
    let hidden_group = browser
        .state()
        .sidebar_group_of(hidden_tab.as_str())
        .expect("hidden group created")
        .id
        .clone();
    let kept_tab = browser.new_tab(cx, "https://kept-pin.example/");
    browser.set_pin(cx, &kept_tab, Some(state::model::TabPin::Row));
    let active_on_work = browser.new_tab(cx, "https://active-unpinned.example/");

    let base_time = browser
        .state()
        .tabs
        .values()
        .map(|tab| tab.last_active_at)
        .max()
        .unwrap_or(0);
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: hidden_tab.clone(),
            },
            base_time + 1_000,
        )
        .expect("activate hidden");
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: kept_tab.clone(),
            },
            base_time + 2_000,
        )
        .expect("activate kept");
    browser
        .host
        .store()
        .dispatch_at(
            Action::ActivateTab {
                tab: active_on_work,
            },
            base_time + 3_000,
        )
        .expect("activate unpinned");
    cx.run_until_parked();
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: work.clone(),
            patch: state::ProfilePatch {
                pinned_collapsed: Some(true),
                ..Default::default()
            },
        },
    );

    let tab_slot = cx.update(|cx| cx.new(|_| DummySlotView));
    let tab_handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                tab_slot.into(),
            )
            .for_key(hidden_tab.as_str().to_owned()),
            cx,
        )
    });
    let group_slot = cx.update(|cx| cx.new(|_| DummySlotView));
    let group_handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarGroupRow,
                crate::chrome_slots::Composition::Replace,
                group_slot.into(),
            )
            .for_key(hidden_group.as_str().to_owned()),
            cx,
        )
    });

    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);

    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert_eq!(
        slides(&browser, cx).len(),
        2,
        "keyed slots in a hidden pinned entry must not disable swipe snapshots when the pinned section is folded"
    );
    swipe(&browser, cx, 0.0, ScrollPhase::Ended);
    browser.settle_rows(cx);

    cx.update(|cx| {
        tab_handle.dispose(cx);
        group_handle.dispose(cx);
    });

    browser.switch_profile(cx, &work);
    let mut live = folder(FolderKind::PullRequests);
    live.after = Some(None);
    live.profile_id = work.clone();
    let data = FolderData {
        items: vec![pr("1", Section::Authored, None)],
        status: Some(Status {
            state: FetchState::Idle,
            last_fetch: Some(0),
            error: None,
        }),
        ..FolderData::default()
    };
    browser.host.set_live_folder(live, data);
    let live_tab = browser.new_tab(cx, "https://github.com/o/r/pull/1");
    browser.act(
        cx,
        Action::SetTabLiveItem {
            tab: live_tab.clone(),
            live_item: Some(state::model::LiveItem {
                folder_id: "lf".into(),
                item_id: "1".into(),
                completed: false,
            }),
            home: None,
        },
    );
    browser.activate_tab(cx, &live_tab);
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: work.clone(),
            patch: state::ProfilePatch {
                pinned_collapsed: Some(true),
                ..Default::default()
            },
        },
    );
    let kept_slot = cx.update(|cx| cx.new(|_| DummySlotView));
    let kept_handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                kept_slot.into(),
            )
            .for_key(kept_tab.as_str().to_owned()),
            cx,
        )
    });

    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);

    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert_eq!(
        slides(&browser, cx).len(),
        2,
        "when a live folder is the retained folded slot, keyed slots in pinned entries must not disable swipe snapshots"
    );

    cx.update(|cx| kept_handle.dispose(cx));
    browser.remove_window(cx);
}

#[gpui::test]
fn a_keyed_row_kept_by_an_outer_folded_group_keeps_its_page_live(cx: &mut TestAppContext) {
    use gpui::AppContext as _;
    let _clock = SteppedClock::start();
    let browser = two_pages_of_tiles(cx, true);
    let home = browser.profile();
    let work = browser.state().profile_order[1].clone();
    browser.switch_profile(cx, &work);
    let kept = browser.new_tab(cx, "https://kept.example/");
    let inner_sibling = browser.new_tab(cx, "https://inner.example/");
    let outer_sibling = browser.new_tab(cx, "https://outer.example/");
    let group = |cx: &mut TestAppContext, tabs: Vec<state::TabId>, name: &str| {
        let action = Action::GroupTabs {
            tabs,
            name: name.into(),
            pinned: false,
        };
        browser.act(cx, action);
    };
    let inner_tabs = vec![kept.clone(), inner_sibling.clone()];
    group(
        cx,
        vec![kept.clone(), inner_sibling, outer_sibling.clone()],
        "Outer",
    );
    group(cx, inner_tabs, "Inner");
    let id_of = |tab: &state::TabId| {
        let state = browser.state();
        state.group_of(tab.as_str()).expect("a group").id.clone()
    };
    let (inner, outer) = (id_of(&kept), id_of(&outer_sibling));
    assert_ne!(inner, outer, "the groups nest");
    let active = browser.new_tab(cx, "https://active.example/");
    browser.activate_tab(cx, &active);
    for (group, shown) in [(&outer, vec![kept.clone()]), (&inner, Vec::new())] {
        browser.act(
            cx,
            Action::UpdateGroup {
                group: group.clone(),
                patch: state::GroupPatch {
                    collapsed: Some(true),
                    shown_tab_ids: Some(shown),
                    ..Default::default()
                },
            },
        );
    }
    let state = browser.state();
    let shown = |id: &state::GroupId| state.groups[id].shown_tab_ids.clone().unwrap_or_default();
    assert_eq!(shown(&outer), std::slice::from_ref(&kept));
    assert!(shown(&inner).is_empty() && state.groups[&inner].collapsed);
    browser.settle_rows(cx);
    browser.redraw(cx);
    let row: &'static str = Box::leak(format!("tab-row:{}", kept.as_str()).into_boxed_str());
    assert!(browser.bounds(cx, row).is_some(), "the kept row is drawn");

    let view = cx.update(|cx| cx.new(|_| DummySlotView));
    let handle = cx.update(|cx| {
        crate::chrome_slots::register(
            crate::chrome_slots::view_contribution(
                "t3-code",
                crate::chrome_slots::SlotId::SidebarTabRow,
                crate::chrome_slots::Composition::Replace,
                view.into(),
            )
            .for_key(kept.as_str().to_owned()),
            cx,
        )
    });
    browser.switch_profile(cx, &home);
    browser.settle_rows(cx);
    browser.redraw(cx);
    swipe(&browser, cx, 0.0, ScrollPhase::Began);
    for _ in 0..4 {
        swipe(&browser, cx, -40.0, ScrollPhase::Changed);
    }
    assert!(
        slides(&browser, cx).is_empty(),
        "a row the outer folded group keeps on screen must render live"
    );
    cx.update(|cx| handle.dispose(cx));
    browser.remove_window(cx);
}
