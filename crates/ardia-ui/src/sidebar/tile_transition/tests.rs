use std::time::{Duration, Instant};

use ardia_state::settings::SelectedTopApp;
use ardia_theme::{IconTheme, RgbaColor};
use gpui::{Hsla, Rgba};

use super::*;
use crate::primitives::theme_bridge::{gradient_t, hsla};
use crate::sidebar::pinned_grid::{TileLook, TileStyle};
use crate::sidebar::row_look;

const LOOK: LookKey = (true, false, false, SelectedTopApp::Ring);
const PITCH: [f32; 2] = [61.0, 47.0];
const STRIPE: u32 = 0x635BFF;
const GITHUB: u32 = 0x24292F;

fn colour(hex: u32) -> Hsla {
    hsla(RgbaColor::hex(hex))
}

fn swatch(hex: u32) -> TileSwatch {
    TileSwatch::flat(TileLook {
        fill: colour(hex),
        ring: Some((gpui::white().opacity(0.3), 3.0)),
        inner: None,
        white_glyph: true,
    })
}

fn cell(index: usize) -> [f32; 2] {
    [
        (index % 3) as f32 * PITCH[0] + 27.5,
        (index / 3) as f32 * PITCH[1] + 20.5,
    ]
}

fn seen(key: &str, index: usize, hex: u32) -> Seen {
    Seen {
        key: key.to_owned(),
        tab: key.to_owned(),
        center: cell(index),
        swatch: Some(swatch(hex)),
    }
}

fn spots(key: &str) -> Option<[f32; 2]> {
    let index = match key {
        "gmail" => 0,
        "x" => 1,
        "github" => 2,
        "stripe" => 3,
        "youtube" => 4,
        "photos" => 5,
        _ => return None,
    };
    Some(cell(index))
}

fn index_of(key: &str) -> usize {
    ["gmail", "x", "github", "stripe", "youtube", "photos"]
        .iter()
        .position(|k| *k == key)
        .unwrap_or_default()
}

fn switch(track: &mut Track, key: &str, now: Instant) -> bool {
    track.step(
        LOOK,
        Some(seen(key, index_of(key), STRIPE)),
        &spots,
        PITCH,
        false,
        now,
    )
}

fn coverage(fx: &TileEffect, size: [f32; 2], at: [f32; 2]) -> f32 {
    match fx.sweep(colour(STRIPE), colour(GITHUB)) {
        Sweep::Solid(color) => color.a,
        Sweep::Toward(stops, _) => {
            let (angle, offsets) = stop_offsets(fx.u, size, stops);
            let t = gradient_t(angle, offsets, size, at);
            match fx.phase {
                Phase::Drain => t,
                Phase::Fill => 1.0 - t,
            }
        }
    }
}

fn along(u: [f32; 2], size: [f32; 2], at: [f32; 2]) -> f32 {
    let reach = (size[0] * u[0].abs() + size[1] * u[1].abs()) * 0.5;
    let dot = (at[0] - size[0] * 0.5) * u[0] + (at[1] - size[1] * 0.5) * u[1];
    (dot + reach) / (2.0 * reach)
}

fn samples(size: [f32; 2]) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for i in 0..=6 {
        for j in 0..=6 {
            out.push([size[0] * i as f32 / 6.0, size[1] * j as f32 / 6.0]);
        }
    }
    out
}

fn unit(v: [f32; 2]) -> [f32; 2] {
    let length = v[0].hypot(v[1]);
    [v[0] / length, v[1] / length]
}

#[test]
fn directional_gradient_lands_its_stops_on_the_exact_corners_of_rectangular_tiles() {
    let directions = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [1.0, 1.0],
        [1.0, -1.0],
        [-1.0, 1.0],
        [-1.0, -1.0],
        [122.0, -47.0],
        [-61.0, 47.0],
    ];
    for size in [[55.0, 41.0], [120.0, 41.0], [55.0, 34.0], [30.0, 41.0]] {
        for direction in directions {
            let u = unit(direction);
            let (angle, offsets) = stop_offsets(u, size, [0.0, 1.0]);
            for at in samples(size) {
                let expected = along(u, size, at);
                let got = gradient_t(angle, offsets, size, at);
                assert!(
                    (got - expected.clamp(0.0, 1.0)).abs() < 1e-3,
                    "size {size:?} u {u:?} at {at:?}: {got} vs {expected}"
                );
            }
        }
    }
}

#[test]
fn drains_and_fills_start_and_settle_without_a_pop() {
    let u = unit([122.0, -47.0]);
    let size = [55.0, 41.0];
    for phase in [Phase::Drain, Phase::Fill] {
        let at = |progress: f32| TileEffect {
            phase,
            u,
            progress,
            from: swatch(STRIPE),
            to: swatch(GITHUB),
        };
        let shown = |progress: f32| match phase {
            Phase::Drain => 1.0 - progress,
            Phase::Fill => progress,
        };
        for progress in [0.0, 1.0] {
            for point in samples(size) {
                let got = coverage(&at(progress), size, point);
                assert!((got - shown(progress)).abs() < 1e-4, "{phase:?} {progress}");
            }
        }
        let half = at(0.5);
        let entry = [0.0, size[1]];
        let exit = [size[0], 0.0];
        let (near, far) = (coverage(&half, size, entry), coverage(&half, size, exit));
        match phase {
            Phase::Drain => assert!(near < 0.01 && far > 0.99),
            Phase::Fill => assert!(near > 0.99 && far < 0.01),
        }
    }
    let settled = TileEffect {
        phase: Phase::Fill,
        u,
        progress: 1.0,
        from: swatch(STRIPE),
        to: swatch(GITHUB),
    };
    match settled.sweep(colour(STRIPE), colour(GITHUB)) {
        Sweep::Toward(_, [body, _]) => {
            let (got, want) = (Rgba::from(body), Rgba::from(colour(GITHUB)));
            assert!((got.r - want.r).abs() < 1e-3 && (got.b - want.b).abs() < 1e-3);
        }
        Sweep::Solid(_) => panic!("a move between tiles sweeps"),
    }
}

#[test]
fn stripe_to_github_drains_into_the_top_right_and_fills_from_the_bottom_left() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    assert!(!switch(&mut track, "stripe", t0));
    assert!(switch(&mut track, "github", t0));
    let total = total_ms((2.0f32).hypot(1.0));
    let at = |share: f32| t0 + Duration::from_secs_f32(total * share / 1000.0);
    let drain = track.effect("stripe", at(0.45)).expect("stripe drains");
    let fill = track.effect("github", at(0.45)).expect("github fills");
    assert_eq!((drain.phase, fill.phase), (Phase::Drain, Phase::Fill));
    assert!(drain.u[0] > 0.0 && drain.u[1] < 0.0);
    assert_eq!(drain.u, fill.u);
    assert!(drain.progress > 0.0 && drain.progress < 1.0);
    assert!(fill.progress > 0.0 && fill.progress < 1.0);
    let early = track.effect("github", at(0.1)).expect("github waits");
    assert_eq!(early.progress, 0.0);
    let size = [55.0, 41.0];
    let mid = track.effect("stripe", at(0.3)).expect("stripe mid drain");
    assert!(coverage(&mid, size, [size[0], 0.0]) > coverage(&mid, size, [0.0, size[1]]));
    assert!(track.moving(at(0.99)));
    assert!(!track.moving(at(1.01)));
    assert!(track.effect("github", at(1.01)).is_none());
    assert!(track.effect("youtube", at(0.45)).is_none());
}

#[test]
fn the_handoff_never_leaves_both_tiles_empty() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    switch(&mut track, "github", t0);
    let total = total_ms((2.0f32).hypot(1.0)) as u64;
    for ms in 0..total {
        let now = t0 + Duration::from_millis(ms);
        let lit = |key: &str| track.effect(key, now).map_or(0.0, |fx| fx.presence());
        let shown = lit("stripe") + lit("github");
        assert!(shown >= 0.35, "{ms} ms: only {shown} of a tile is lit");
    }
}

#[test]
fn a_mid_flight_retarget_drains_the_half_filled_tile_from_where_it_stands() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    switch(&mut track, "github", t0);
    let t1 = t0 + Duration::from_millis(60);
    let before = track.effect("github", t1).expect("github fills");
    assert!(before.progress > 0.1 && before.progress < 0.9);
    switch(&mut track, "youtube", t1);
    let after = track.effect("github", t1).expect("github drains");
    assert_eq!(after.phase, Phase::Drain);
    assert!((after.presence() - before.presence()).abs() < 1e-4);
    let stripe = track.effect("stripe", t1).expect("stripe keeps draining");
    assert_eq!(stripe.phase, Phase::Drain);
    assert!(track.effect("youtube", t1).is_some());
    let later = t1 + Duration::from_millis(400);
    assert!(!track.moving(later));
}

#[test]
fn a_reversal_refills_the_draining_tile_from_its_remaining_pool() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "youtube", t0);
    switch(&mut track, "x", t0);
    let t1 = t0 + Duration::from_millis(15);
    let draining = track.effect("youtube", t1).expect("youtube drains");
    assert!(draining.progress > 0.1 && draining.progress < 0.9);
    switch(&mut track, "youtube", t1);
    let filling = track.effect("youtube", t1).expect("youtube refills");
    assert_eq!(filling.phase, Phase::Fill);
    assert!(filling.u[1] > 0.0 && draining.u[1] < 0.0);
    let size = [55.0, 41.0];
    for point in samples(size) {
        let (was, now) = (
            coverage(&draining, size, point),
            coverage(&filling, size, point),
        );
        assert!((was - now).abs() < 2e-3, "{point:?}: {was} then {now}");
    }
    let next = track
        .effect("youtube", t1 + Duration::from_millis(8))
        .expect("youtube keeps filling");
    assert!(next.progress > filling.progress);
    assert!(track.effect("x", t1).is_none());
}

#[test]
fn rapid_switching_keeps_at_most_three_tiles_draining() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "gmail", t0);
    for (step, key) in ["x", "github", "stripe", "youtube", "photos", "gmail"]
        .iter()
        .enumerate()
    {
        switch(
            &mut track,
            key,
            t0 + Duration::from_millis(80 * step as u64 + 80),
        );
    }
    let now = t0 + Duration::from_millis(80 * 6);
    let drains = track
        .runs
        .iter()
        .filter(|run| run.phase == Phase::Drain)
        .count();
    assert!(drains <= 3);
    assert_eq!(
        track.runs.iter().filter(|r| r.phase == Phase::Fill).count(),
        1
    );
    assert!(track.moving(now));
}

#[test]
fn leaving_or_entering_the_grid_fades_in_place_and_the_first_frame_never_animates() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    assert!(!switch(&mut track, "stripe", t0));
    assert!(track.step(LOOK, None, &spots, PITCH, false, t0));
    let out = track
        .effect("stripe", t0 + Duration::from_millis(55))
        .expect("fades out");
    assert!(!out.directional());
    assert!(out.presence() > 0.0 && out.presence() < 1.0);
    let back = t0 + Duration::from_millis(500);
    assert!(switch(&mut track, "github", back));
    let into = track.effect("github", back).expect("fades in");
    assert!(!into.directional());
    match into.sweep(into.from.wash, into.to.wash) {
        Sweep::Solid(color) => assert_eq!(color.a, 0.0),
        Sweep::Toward(..) => panic!("a fade has no direction"),
    }
    let mut changed = track.clone();
    let mut dark_glass = LOOK;
    dark_glass.1 = true;
    assert!(!changed.step(
        dark_glass,
        Some(seen("x", 1, GITHUB)),
        &spots,
        PITCH,
        false,
        back
    ));
    assert!(!changed.moving(back));
}

#[test]
fn a_folder_swapping_its_shown_member_crossfades_in_place() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    let member = |tab: &str, hex: u32| Seen {
        key: "folder:work".into(),
        tab: tab.into(),
        center: cell(0),
        swatch: Some(swatch(hex)),
    };
    track.step(LOOK, Some(member("mail", STRIPE)), &spots, PITCH, false, t0);
    assert!(track.step(LOOK, Some(member("docs", GITHUB)), &spots, PITCH, false, t0));
    let fx = track.effect("folder:work", t0).expect("crossfades");
    assert_eq!(fx.phase, Phase::Fill);
    assert!(!fx.directional());
    assert_eq!(fx.from.wash, colour(STRIPE));
}

#[test]
fn a_joined_split_tile_takes_the_drain_without_painting_a_fill() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    let joined = Seen {
        swatch: None,
        ..seen("youtube", 4, GITHUB)
    };
    assert!(track.step(LOOK, Some(joined), &spots, PITCH, false, t0));
    assert!(track.effect("stripe", t0).is_some());
    assert!(track.effect("youtube", t0).is_none());
}

#[test]
fn reduced_motion_swaps_instantly_and_closing_the_window_forgets_every_track() {
    let win = "tile-fx-window";
    let owner = track_key(win, Surface::Sidebar, "profile");
    crate::sidebar::motion_clock::step_by_hand();
    step(
        &owner,
        LOOK,
        Some(seen("stripe", 3, STRIPE)),
        &spots,
        PITCH,
        true,
    );
    assert!(step(
        &owner,
        LOOK,
        Some(seen("github", 2, GITHUB)),
        &spots,
        PITCH,
        true
    ));
    assert!(in_motion(win));
    assert!(effect(win, Surface::Sidebar, "profile", "github").is_some());
    assert!(effect(win, Surface::Sidebar, "other", "github").is_none());
    assert!(effect(win, Surface::Strip, "profile", "github").is_none());
    crate::sidebar::motion_clock::note_still(true);
    assert!(!step(
        &owner,
        LOOK,
        Some(seen("x", 1, GITHUB)),
        &spots,
        PITCH,
        true
    ));
    assert!(!in_motion(win));
    crate::sidebar::motion_clock::note_still(false);
    assert_eq!(
        crate::window::forget::kept_named(win, "tile_transition::TRACKS"),
        1
    );
    crate::window::forget::forget_registered(win);
    assert_eq!(
        crate::window::forget::kept_named(win, "tile_transition::TRACKS"),
        0
    );
    crate::sidebar::motion_clock::run_freely();
}

#[test]
fn the_oklab_bridge_from_stripe_blue_to_github_charcoal_stays_cool_and_never_greys_through_black() {
    let bridge = Rgba::from(mix(colour(STRIPE), colour(GITHUB), 0.5));
    assert!(bridge.b > bridge.r && bridge.b > bridge.g);
    assert!(bridge.b > 0.3);
    let fading = Rgba::from(mix(colour(STRIPE), Hsla::transparent_black(), 0.5));
    let stripe = Rgba::from(colour(STRIPE));
    assert!((fading.r - stripe.r).abs() < 1e-3 && (fading.b - stripe.b).abs() < 1e-3);
    assert!((fading.a - 0.5).abs() < 1e-4);
}

#[test]
fn swatches_follow_every_selected_top_app_mode() {
    let state = ardia_state::BrowserState::from_session(
        ardia_state::persistence::session::SessionData::fresh(
            ardia_state::persistence::session::LoadOptions::default(),
        ),
        0,
    );
    let template = IconTheme::Template {
        mean: RgbaColor::hex(STRIPE),
        spread: 0.0,
    };
    let blur = IconTheme::Blur {
        mean: RgbaColor::hex(0xEA4335),
        spread: 0.4,
    };
    for appearance in [gpui::WindowAppearance::Dark, gpui::WindowAppearance::Light] {
        let mut look = crate::look::Look::new(&state, "missing", appearance);
        let style = |quiet: bool, mode: SelectedTopApp| TileStyle {
            quiet,
            tokens: row_look::sidebar_tokens(look.dark, false),
            mode,
        };
        look.glass = false;
        let classic = TileSwatch::of(template, &look, style(false, SelectedTopApp::Ring));
        assert_eq!(classic.wash, colour(STRIPE));
        assert!(classic.look.white_glyph && classic.settle == Settle::Flat);
        let blurred = TileSwatch::of(blur, &look, style(false, SelectedTopApp::Ring));
        assert_eq!(blurred.settle, Settle::Backdrop);
        let outline = TileSwatch::of(template, &look, style(false, SelectedTopApp::Outline));
        assert_eq!(outline.wash.a, 0.0);
        assert!(outline.look.ring.is_some());
        let quiet = TileSwatch::of(template, &look, style(true, SelectedTopApp::Ring));
        assert_eq!(
            quiet.wash,
            row_look::sidebar_tokens(look.dark, false).quiet_tile_live
        );
        look.glass = true;
        let glass = TileSwatch::of(template, &look, style(false, SelectedTopApp::Ring));
        assert_eq!(glass.settle, Settle::Glass(template));
        assert_eq!(glass.look.fill.a, 0.0);
        assert!(glass.wash.a > 0.0 && !glass.look.white_glyph);
        let clear = TileSwatch::of(
            IconTheme::Default,
            &look,
            style(false, SelectedTopApp::Ring),
        );
        assert!(clear.wash.a > 0.0);
        let glass_outline = TileSwatch::of(template, &look, style(false, SelectedTopApp::Outline));
        assert_eq!(glass_outline.settle, Settle::Flat);
    }
}

fn leave(track: &mut Track, now: Instant) -> bool {
    track.step(LOOK, None, &spots, PITCH, false, now)
}

#[test]
fn an_exit_before_the_fill_shows_never_flashes_and_a_partial_fill_fades_from_what_shows() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    switch(&mut track, "github", t0);
    leave(&mut track, t0 + Duration::from_millis(5));
    assert!(
        track
            .effect("github", t0 + Duration::from_millis(5))
            .is_none()
    );
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    switch(&mut track, "github", t0);
    let t1 = t0 + Duration::from_millis(45);
    let shown = track.effect("github", t1).expect("github fills").presence();
    assert!(shown > 0.05 && shown < 0.95);
    leave(&mut track, t1);
    let fading = track.effect("github", t1).expect("github fades");
    assert_eq!(fading.phase, Phase::Drain);
    assert!((fading.on_screen().wash.a - shown * colour(GITHUB).a).abs() < 0.02);
}

#[test]
fn fade_outs_share_the_three_drain_cap() {
    let t0 = crate::sidebar::motion_clock::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut track = Track::default();
    switch(&mut track, "gmail", t0);
    leave(&mut track, at(1));
    for (n, key) in ["x", "github", "stripe", "youtube"].iter().enumerate() {
        let picked = 5 + 25 * n as u64;
        switch(&mut track, key, at(picked));
        leave(&mut track, at(picked + 20));
    }
    let drains = track
        .runs
        .iter()
        .filter(|run| run.phase == Phase::Drain)
        .count();
    assert_eq!(drains, 3);
    assert!(track.effect("gmail", at(100)).is_none());
}

#[test]
fn reselecting_a_fading_pin_resumes_from_what_shows() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "stripe", t0);
    leave(&mut track, t0);
    let t1 = t0 + Duration::from_millis(30);
    let before = track
        .effect("stripe", t1)
        .expect("stripe fades")
        .on_screen()
        .wash
        .a;
    assert!(before > 0.1 && before < 0.9);
    switch(&mut track, "stripe", t1);
    let after = track
        .effect("stripe", t1)
        .expect("stripe returns")
        .on_screen()
        .wash
        .a;
    assert!((after - before).abs() < 0.02, "{before} then {after}");
}

#[test]
fn an_interrupted_folder_crossfade_resumes_from_the_colour_on_screen() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    let member = |tab: &str, hex: u32| Seen {
        key: "folder:work".into(),
        tab: tab.into(),
        center: cell(0),
        swatch: Some(swatch(hex)),
    };
    track.step(LOOK, Some(member("mail", STRIPE)), &spots, PITCH, false, t0);
    track.step(LOOK, Some(member("docs", GITHUB)), &spots, PITCH, false, t0);
    let t1 = t0 + Duration::from_millis(40);
    let before = track
        .effect("folder:work", t1)
        .expect("crossfades")
        .on_screen()
        .wash;
    track.step(LOOK, Some(member("mail", STRIPE)), &spots, PITCH, false, t1);
    let after = track
        .effect("folder:work", t1)
        .expect("crossfades back")
        .on_screen()
        .wash;
    let (b, a) = (Rgba::from(before), Rgba::from(after));
    assert!(
        (b.r - a.r).abs() < 0.01 && (b.b - a.b).abs() < 0.01,
        "{b:?} then {a:?}"
    );
}

#[test]
fn a_half_filled_tile_retargeted_onward_keeps_its_lit_edge() {
    let t0 = crate::sidebar::motion_clock::now();
    let mut track = Track::default();
    switch(&mut track, "gmail", t0);
    switch(&mut track, "x", t0);
    let t1 = t0 + Duration::from_millis(50);
    let before = track.effect("x", t1).expect("x fills");
    assert!(before.presence() > 0.1 && before.presence() < 0.9);
    switch(&mut track, "github", t1);
    let after = track.effect("x", t1).expect("x drains");
    assert_eq!(after.phase, Phase::Drain);
    let size = [55.0, 41.0];
    for point in samples(size) {
        let (was, now) = (
            coverage(&before, size, point),
            coverage(&after, size, point),
        );
        assert!((was - now).abs() < 2e-3, "{point:?}: {was} then {now}");
    }
}

#[test]
fn forgetting_an_emptied_grid_stops_a_phantom_drain_when_the_pin_returns() {
    let win = "tile-fx-empty";
    let owner = track_key(win, Surface::Sidebar, "profile");
    crate::sidebar::motion_clock::step_by_hand();
    step(
        &owner,
        LOOK,
        Some(seen("stripe", 3, STRIPE)),
        &spots,
        PITCH,
        true,
    );
    forget_grid(win, "profile");
    assert!(!step(&owner, LOOK, None, &spots, PITCH, true));
    assert!(effect(win, Surface::Sidebar, "profile", "stripe").is_none());
    crate::window::forget::forget_registered(win);
    crate::sidebar::motion_clock::run_freely();
}
