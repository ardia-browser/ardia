use crate::common::{World, check_invariants, reloaded};
use state::WindowId;
use state::actions::{Action, Topics};
use state::model::Frame;
use state::window_fit::{Display, Rect, fit_on_displays};
use state::windows::{WindowKind, WindowPlacement};

fn little(w: &mut World) -> WindowId {
    w.act(Action::OpenWindow {
        kind: WindowKind::LittleArdia,
        profile: None,
        url: Some("link.com".into()),
        frame: None,
    })
    .window
    .unwrap()
}

fn framed(window: &WindowId, frame: Frame, fitted: bool) -> Action {
    Action::SetWindowFrame {
        window: window.clone(),
        frame: Some(frame),
        maximized: false,
        fitted,
    }
}

#[test]
fn a_reported_frame_is_saved_and_comes_back_after_a_relaunch() {
    let mut w = World::new();
    let win = w.open();
    let frame = Frame::new(100.0, 162.0, 1100.0, 700.0);
    let out = w.act(framed(&win, frame, false));
    assert!(out.changes.topics.contains(Topics::WINDOWS));
    assert!(!out.changes.topics.contains(Topics::SETTINGS));
    assert_eq!(w.state.windows[&win].frame, Some(frame));
    let back = reloaded(&w.state, w.now);
    assert_eq!(back.windows[&win].frame, Some(frame));
    assert!(
        w.state
            .session_json()
            .contains("\"frame\":[100,162,1100,700]")
    );
    check_invariants(&w.state);
}

#[test]
fn the_same_frame_twice_changes_nothing() {
    let mut w = World::new();
    let win = w.open();
    let frame = Frame::new(10.0, 20.0, 900.0, 700.0);
    w.act(framed(&win, frame, false));
    let again = w.act(framed(&win, frame, false));
    assert!(!again.changes.topics.contains(Topics::WINDOWS));
}

#[test]
fn an_unusable_frame_is_dropped() {
    let mut w = World::new();
    let win = w.open();
    w.act(framed(&win, Frame::new(0.0, 0.0, 0.0, 700.0), false));
    assert_eq!(w.state.windows[&win].frame, None);
}

#[test]
fn explicitly_clearing_the_frame_still_removes_the_placement() {
    let mut w = World::new();
    let win = w.open();
    maximized(&mut w, &win);
    w.act(Action::SetWindowFrame {
        window: win.clone(),
        frame: None,
        maximized: false,
        fitted: false,
    });
    let saved = &w.state.windows[&win];
    assert_eq!(saved.frame, None);
    assert!(!saved.maximized);
}

#[test]
fn resizing_little_ardia_by_hand_becomes_its_size_for_next_time() {
    let mut w = World::new();
    w.open();
    let small = little(&mut w);
    let out = w.act(framed(
        &small,
        Frame::new(300.0, 200.0, 700.4, 520.6),
        false,
    ));
    assert!(out.changes.topics.contains(Topics::SETTINGS));
    assert_eq!(w.state.settings.little_ardia_size, [700.0, 521.0]);
    w.act(framed(&small, Frame::new(40.0, 90.0, 700.4, 520.6), false));
    assert_eq!(
        w.state.settings.little_ardia_size,
        [700.0, 521.0],
        "moving keeps the size"
    );
    assert_eq!(
        reloaded(&w.state, w.now).settings.little_ardia_size,
        [700.0, 521.0]
    );
}

#[test]
fn a_little_ardia_size_the_app_fitted_isnt_remembered() {
    let mut w = World::new();
    w.open();
    let small = little(&mut w);
    let out = w.act(framed(&small, Frame::new(300.0, 200.0, 640.0, 480.0), true));
    assert!(!out.changes.topics.contains(Topics::SETTINGS));
    assert_eq!(w.state.settings.little_ardia_size, [900.0, 640.0]);
    assert_eq!(
        w.state.windows[&small].frame,
        Some(Frame::new(300.0, 200.0, 640.0, 480.0))
    );
}

#[test]
fn resizing_a_main_window_leaves_the_little_ardia_size_alone() {
    let mut w = World::new();
    let win = w.open();
    w.act(framed(&win, Frame::new(0.0, 0.0, 700.0, 500.0), false));
    assert_eq!(w.state.settings.little_ardia_size, [900.0, 640.0]);
}

fn maximized(w: &mut World, window: &WindowId) -> WindowPlacement {
    let frame = Frame::new(100.0, 162.0, 1100.0, 700.0);
    w.act(Action::SetWindowFrame {
        window: window.clone(),
        frame: Some(frame),
        maximized: true,
        fitted: false,
    });
    WindowPlacement {
        frame,
        maximized: true,
    }
}

#[test]
fn closing_a_last_window_with_only_a_new_tab_keeps_its_placement() {
    let mut w = World::new();
    let win = w.open();
    let placement = maximized(&mut w, &win);
    w.act(Action::CloseWindow { window: win });
    assert!(w.state.closed.windows.is_empty());
    let back = reloaded(&w.state, w.now);
    assert_eq!(back.last_window_placement(), Some(placement));
}

#[test]
fn starting_fresh_keeps_the_placement_of_the_window_left_open() {
    let mut w = World::new();
    let win = w.open();
    let placement = maximized(&mut w, &win);
    w.set_setting("restoreSession", false);
    let back = reloaded(&w.state, w.now);
    assert!(back.windows.is_empty());
    assert_eq!(back.last_window_placement(), Some(placement));
}

#[test]
fn only_the_last_window_to_close_sets_the_placement() {
    let mut w = World::new();
    let first = w.open();
    let second = w.open();
    maximized(&mut w, &first);
    w.act(Action::CloseWindow { window: first });
    assert_eq!(w.state.last_window_placement(), None);
    let frame = Frame::new(10.0, 20.0, 900.0, 700.0);
    w.act(framed(&second, frame, false));
    w.act(Action::CloseWindow { window: second });
    assert_eq!(
        w.state.last_window_placement(),
        Some(WindowPlacement {
            frame,
            maximized: false
        })
    );
}

fn check_restore_layouts(frame: Frame) {
    let saved = Rect {
        x: frame.x,
        y: frame.y,
        w: frame.width,
        h: frame.height,
    };
    let monitor = |x, y, w, h| {
        let bounds = Rect { x, y, w, h };
        Display {
            bounds,
            visible: Rect {
                y: y + 32.,
                h: h - 32.,
                ..bounds
            },
        }
    };
    for scale in [1., 1.25, 1.5, 2.] {
        let primary = monitor(0., 0., 1600. / scale, 900. / scale);
        let width = 1920. / scale;
        let left = monitor(-width, -120., width, 1080. / scale);
        let right = monitor(primary.bounds.w, 0., width, 1080. / scale);
        for (displays, main, expected) in [
            (vec![primary, left], 0, 1),
            (vec![left, primary], 1, 0),
            (vec![primary], 0, 0),
            (vec![right, primary], 1, 1),
            (vec![left], 0, 0),
        ] {
            let (index, placed) = fit_on_displays(saved, &displays, Some(main)).unwrap();
            assert_eq!(index, expected);
            let area = displays[index].visible;
            assert!(
                placed.usable() && area.holds(placed),
                "{placed:?} on {area:?}"
            );
            assert_eq!(placed.w, saved.w.min(area.w));
            assert_eq!(placed.h, saved.h.min(area.h));
            if area.holds(saved) {
                assert_eq!(placed, saved);
            }
            assert_eq!(
                fit_on_displays(placed, &displays, Some(main)),
                Some((index, placed))
            );
        }
    }
}

#[test]
fn unusable_reports_cannot_replace_the_restore_frame_during_display_changes() {
    let normal = Frame::new(-1480., -80., 1100., 700.);
    let mut w = World::new();
    let win = w.open();
    let report = |frame, maximized| Action::SetWindowFrame {
        window: win.clone(),
        frame: Some(frame),
        maximized,
        fitted: false,
    };
    let fullscreen = |on: bool| Action::SetFullScreen {
        window: win.clone(),
        on,
        display: on.then(|| "left".into()),
    };
    for (step, maximized, restored) in [
        (report(normal, false), false, None),
        (report(normal, true), true, Some(normal)),
        (fullscreen(true), true, Some(normal)),
        (fullscreen(false), true, Some(normal)),
        (report(normal, false), false, Some(normal)),
    ] {
        w.act(step);
        for invalid in [
            Frame::new(0., 0., 0., 700.),
            Frame::new(0., 0., 1100., 0.),
            Frame::new(f64::NAN, 0., 1100., 700.),
        ] {
            for flag in [false, true] {
                let out = w.act(report(invalid, flag));
                let after = &w.state.windows[&win];
                assert_eq!(after.frame, Some(normal), "{invalid:?}, maximized={flag}");
                assert_eq!(after.maximized, maximized);
                assert_eq!(after.restored_frame, restored);
                assert!(!out.changes.topics.contains(Topics::WINDOWS));
                let back = reloaded(&w.state, w.now);
                let saved = &back.windows[&win];
                assert_eq!(saved.maximized, maximized);
                assert_eq!(saved.restored_frame, restored);
                assert_eq!(saved.frame, Some(normal));
                check_restore_layouts(saved.frame.unwrap());
            }
        }
    }
}
