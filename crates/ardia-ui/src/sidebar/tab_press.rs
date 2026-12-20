use std::cell::RefCell;
use std::rc::Rc;

use ardia_state::TabId;
use gpui::{App, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Window};

use crate::sidebar::drag_motion::LIFT_SLOP;

#[derive(Clone, Debug, PartialEq)]
struct Held {
    serial: u64,
    tab: TabId,
    at: Point<f32>,
    modifiers: Modifiers,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

fn points(at: Point<Pixels>) -> Point<f32> {
    Point::new(crate::scale::points(at.x), crate::scale::points(at.y))
}

fn released(
    held: &mut Option<Held>,
    serial: u64,
    tab: &TabId,
    at: Point<f32>,
    lifted: bool,
) -> Option<Modifiers> {
    if held.as_ref().is_none_or(|held| &held.tab != tab) {
        return None;
    }
    let held = held.take()?;
    let moved = (at.x - held.at.x).hypot(at.y - held.at.y);
    (held.serial == serial && !lifted && moved <= LIFT_SLOP).then_some(held.modifiers)
}

pub fn hold(tab: &TabId, event: &MouseDownEvent, window: &Window) {
    let held = Held {
        serial: window.mouse_down_serial(),
        tab: tab.clone(),
        at: points(event.position),
        modifiers: event.modifiers,
    };
    HELD.with(|cell| *cell.borrow_mut() = Some(held));
}

pub fn on_release(
    tab: TabId,
    act: impl Fn(Modifiers, &MouseUpEvent, &mut Window, &mut App) + 'static,
) -> impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static {
    let act = Rc::new(act);
    move |event, window, cx| {
        if event.button != MouseButton::Left {
            return;
        }
        let modifiers = HELD.with(|cell| {
            released(
                &mut cell.borrow_mut(),
                window.mouse_down_serial(),
                &tab,
                points(event.position),
                crate::sidebar::drag::lifted_anywhere(),
            )
        });
        if let Some(modifiers) = modifiers {
            let act = Rc::clone(&act);
            let event = event.clone();
            window.defer(cx, move |window, cx| act(modifiers, &event, window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(tab: &str, serial: u64) -> Option<Held> {
        Some(Held {
            serial,
            tab: TabId::from(tab),
            at: Point::new(10.0, 10.0),
            modifiers: Modifiers::none(),
        })
    }

    #[test]
    fn a_release_near_the_press_picks_once() {
        let mut slot = held("a", 4);
        let at = Point::new(10.0 + LIFT_SLOP, 10.0);
        assert!(released(&mut slot, 4, &TabId::from("a"), at, false).is_some());
        assert!(released(&mut slot, 4, &TabId::from("a"), at, false).is_none());
    }

    #[test]
    fn a_release_past_the_lift_slop_or_after_a_lift_is_a_drag() {
        let far = Point::new(10.0, 10.5 + LIFT_SLOP);
        let near = Point::new(12.0, 12.0);
        let mut slot = held("a", 4);
        assert!(released(&mut slot, 4, &TabId::from("a"), far, false).is_none());
        assert!(slot.is_none());
        let mut slot = held("a", 4);
        assert!(released(&mut slot, 4, &TabId::from("a"), near, true).is_none());
        assert!(slot.is_none());
    }

    #[test]
    fn another_tab_leaves_the_press_and_a_stale_press_never_picks() {
        let near = Point::new(11.0, 11.0);
        let mut slot = held("a", 4);
        assert!(released(&mut slot, 4, &TabId::from("b"), near, false).is_none());
        assert!(slot.is_some());
        assert!(released(&mut slot, 5, &TabId::from("a"), near, false).is_none());
        assert!(slot.is_none());
    }
}
