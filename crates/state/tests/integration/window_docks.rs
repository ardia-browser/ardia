use crate::common::{World, check_invariants, reloaded};
use state::actions::Action;
use state::docks::{DockEdge, DockOp};
use state::ids::WindowId;

fn dock(w: &mut World, window: &WindowId, op: DockOp) {
    w.act(Action::Dock {
        window: window.clone(),
        op,
    });
}

fn walk(first: &DockOp, second: &DockOp, last: bool, reload: bool) {
    let edge = DockEdge::Right;
    let mut w = World::new();
    w.set_setting("restoreSession", true);
    let other = (!last).then(|| w.open());
    if let Some(other) = &other {
        dock(
            &mut w,
            other,
            DockOp::Toggle {
                edge: DockEdge::Left,
            },
        );
    }
    let window = w.open();
    let work = w.create_profile("Work");
    w.act(Action::SwitchProfile {
        window: window.clone(),
        profile: work,
    });
    w.open_tab(&window, "https://work.test/");
    for panel in ["notes", "tasks"] {
        dock(
            &mut w,
            &window,
            DockOp::AddPanel {
                edge,
                panel: panel.into(),
            },
        );
    }
    dock(&mut w, &window, first.clone());
    dock(&mut w, &window, second.clone());
    let untouched = other.as_ref().map(|id| w.state.windows[id].docks.clone());
    let expected = w.state.windows[&window].docks.clone();
    w.act(Action::CloseWindow { window });
    if reload {
        w.state = reloaded(&w.state, w.now);
    }
    let action = if last {
        Action::OpenLastWindowOrNew
    } else {
        Action::ReopenClosed { window: None }
    };
    let back = w.act(action).window.unwrap();
    check_invariants(&w.state);
    assert_eq!(w.active_url(&back), "https://work.test/");
    assert_eq!(
        w.state.windows[&back].docks, expected,
        "{first:?} {second:?} last={last} reload={reload}"
    );
    if let Some((other, untouched)) = other.zip(untouched) {
        assert_eq!(w.state.windows[&other].docks, untouched);
    }
}

#[test]
fn each_window_keeps_its_dock_layout_through_close_and_restore() {
    let edge = DockEdge::Right;
    let steps = [
        DockOp::Collapse { edge },
        DockOp::Resize { edge, size: 432.0 },
        DockOp::Activate {
            edge,
            panel: "notes".into(),
        },
        DockOp::MovePanel {
            edge,
            panel: "tasks".into(),
            index: 0,
        },
        DockOp::RemovePanel {
            edge,
            panel: "notes".into(),
        },
    ];
    for first in &steps {
        for second in &steps {
            for last in [false, true] {
                for reload in [false, true] {
                    walk(first, second, last, reload);
                }
            }
        }
    }
}

#[test]
fn closed_windows_without_a_dock_layout_still_reopen() {
    let mut w = World::new();
    let window = w.open();
    w.open_tab(&window, "https://example.test/");
    w.act(Action::CloseWindow { window });
    let entry = w.state.closed.windows.last().unwrap();
    let saved = serde_json::to_value(entry).unwrap();
    assert!(saved["window"].get("docks").is_none());
    w.state = reloaded(&w.state, w.now);
    let back = w.act(Action::OpenLastWindowOrNew).window.unwrap();
    assert!(w.state.windows[&back].docks.is_empty());
    assert_eq!(w.active_url(&back), "https://example.test/");
}
