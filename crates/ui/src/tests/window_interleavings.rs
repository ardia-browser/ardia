use state::{TabId, WindowId};

use crate::omnibox::key_loss::{BarKeyLoss, OpenBar};
use crate::sidebar::edge_peek::{PEEK_CLOSE_DEBOUNCE, PeekGate};
use crate::sidebar::motion_clock;
use crate::sidebar::strip_drag::{self as drag, Release, ScreenRect};

fn paths<T: Copy, const N: usize>(events: &[T]) -> impl Iterator<Item = [T; N]> {
    (0..events.len().pow(N as u32)).map(move |mut code| {
        std::array::from_fn(|_| {
            let event = events[code % events.len()];
            code /= events.len();
            event
        })
    })
}

#[test]
fn a_cross_window_drag_ends_once_and_only_with_its_source() {
    #[derive(Clone, Copy, Debug)]
    enum Event {
        Aim,
        CloseSource,
        CloseTarget,
        CancelSource,
        CancelTarget,
        ReleaseSource,
        ReleaseTarget,
    }
    use Event::*;

    let events = [
        Aim,
        CloseSource,
        CloseTarget,
        CancelSource,
        CancelTarget,
        ReleaseSource,
        ReleaseTarget,
    ];
    let source = WindowId::new("source");
    let target = WindowId::new("target");
    let tab = TabId::new("carried");
    let rect = ScreenRect {
        x: 0.,
        y: 0.,
        w: 100.,
        h: 100.,
    };
    for path in paths::<_, 4>(&events) {
        drag::note_bounds(&source, rect);
        drag::note_bounds(&target, ScreenRect { x: 200., ..rect });
        drag::moved(&source, &tab, (220., 10.));
        let mut active = true;
        let mut target_open = true;
        let mut index = None;
        for event in path {
            match event {
                Aim => {
                    index = (active && target_open).then_some(2);
                    drag::set_insert(&target, index);
                }
                CloseSource => {
                    drag::forget_window(&source);
                    active = false;
                }
                CloseTarget => {
                    drag::forget_window(&target);
                    target_open = false;
                }
                CancelSource => {
                    assert_eq!(drag::cancel_cross(&source), active, "{path:?}");
                    active = false;
                }
                CancelTarget => assert!(!drag::cancel_cross(&target), "{path:?}"),
                ReleaseTarget => assert!(drag::release(&target, &[]).is_none(), "{path:?}"),
                ReleaseSource => {
                    match drag::release(&source, &[]) {
                        Some(Release::Across(landing)) => {
                            assert!(active && target_open, "{path:?}");
                            assert_eq!(
                                (&landing.tab, &landing.window, landing.index),
                                (&tab, &target, index),
                                "{path:?}"
                            );
                        }
                        Some(Release::Outside { .. }) => {
                            assert!(active && !target_open, "{path:?}")
                        }
                        None => assert!(!active, "{path:?}"),
                    }
                    active = false;
                }
            }
            assert_eq!(
                drag::incoming(&target, &[]),
                (active && target_open).then_some((20., 10.)),
                "{path:?}"
            );
            assert_eq!(drag::has_cross_for(&source), active, "{path:?}");
            assert_eq!(
                drag::with(|d| d.inserts.get(&target).copied()),
                index.filter(|_| active && target_open),
                "{path:?}"
            );
            if !active {
                assert!(
                    drag::with(|d| d.from.is_none() && d.tab.is_none() && d.point.is_none()),
                    "{path:?}"
                );
            }
        }
        drag::forget_window(&source);
        drag::forget_window(&target);
    }
}

#[test]
fn an_overlay_peek_waits_for_focus_and_closes_after_the_dropdown_lets_go() {
    #[derive(Clone, Copy, Debug)]
    enum Event {
        RestoreField,
        FocusPage,
        DismissBar,
        LeaveEdge,
        Tick,
    }
    use Event::*;

    let _scope = telemetry::scope::isolated();
    let events = [RestoreField, FocusPage, DismissBar, LeaveEdge, Tick];
    let window = WindowId::new("peek");
    let bar = OpenBar {
        window: window.clone(),
        new_tab: false,
    };
    let start = motion_clock::now();
    for path in paths::<_, 5>(&events) {
        let mut keys = BarKeyLoss::default();
        let mut gate = PeekGate::default();
        let mut now = start;
        assert!(keys.lost_key(&window, true));
        assert!(!gate.show_through_overlay(true, false));
        let mut bar_open = true;
        let mut focused = false;
        let mut over = true;
        let mut shown = false;
        for event in path {
            match event {
                RestoreField | FocusPage if !focused => {
                    focused = true;
                    let restore = bar_open && matches!(event, RestoreField);
                    let bars = if bar_open {
                        std::slice::from_ref(&bar)
                    } else {
                        &[]
                    };
                    let close = keys.became_key(&window, restore, bars);
                    let expected = (bar_open && !restore).then_some(&window);
                    assert!(close.iter().eq(expected), "{path:?} closed {close:?}");
                    bar_open = restore;
                    shown = over;
                    assert_eq!(gate.focus_gained(true), shown, "{path:?}");
                    assert_eq!(gate.opened_through_overlay(), shown, "{path:?}");
                }
                DismissBar => {
                    keys.dismissed(&window);
                    bar_open = false;
                }
                LeaveEdge if over => {
                    over = false;
                    gate.hide(now, false);
                }
                Tick => {
                    now += PEEK_CLOSE_DEBOUNCE;
                    let closes = shown && !over && !bar_open;
                    assert_eq!(gate.due(now, bar_open), closes, "{path:?}");
                    shown &= !closes;
                }
                _ => {}
            }
            gate.recheck(now, bar_open, false);
            assert_eq!(gate.is_out(), shown, "{path:?}");
            assert_eq!(gate.waiting_for_focus(), over && !focused, "{path:?}");
            assert_eq!(
                keys.held().contains(&window),
                bar_open && !focused,
                "{path:?}"
            );
            if !shown && !gate.waiting_for_focus() {
                assert_eq!(gate, PeekGate::default(), "{path:?}");
            }
        }
    }
}
