use std::cell::RefCell;

use ardia_state::{TabId, WindowId};

use super::TAB_CLICK_SLOP;
use crate::sidebar::{motion_clock, strip_drag};

#[derive(Clone, Debug, PartialEq)]
struct SwitchPress {
    window: String,
    tab: TabId,
    at: std::time::Instant,
    point: gpui::Point<gpui::Pixels>,
    left_page: Option<TabId>,
    shows_left_page: bool,
}

thread_local! {
    static SWITCH_PRESS: RefCell<Option<SwitchPress>> = const { RefCell::new(None) };
}

pub(super) fn note_switch_press(
    window: &str,
    tab: &TabId,
    point: gpui::Point<gpui::Pixels>,
    left_page: Option<TabId>,
) {
    SWITCH_PRESS.with(|press| {
        *press.borrow_mut() = Some(SwitchPress {
            window: window.to_owned(),
            tab: tab.clone(),
            at: motion_clock::now(),
            point,
            left_page,
            shows_left_page: false,
        })
    });
}

pub(super) fn forget_left_page() {
    SWITCH_PRESS.with(|press| {
        if let Some(press) = press.borrow_mut().as_mut() {
            press.left_page = None;
        }
    });
}

pub(super) fn page_beneath_drag(window: &WindowId, tab: &TabId) -> Option<TabId> {
    if strip_drag::local_dragged(window).as_ref() != Some(tab) {
        return None;
    }
    let is_off_strip = strip_drag::local_hidden_slot(window).is_none();
    SWITCH_PRESS.with(|press| {
        let mut press = press.borrow_mut();
        let press = press
            .as_mut()
            .filter(|press| press.window == window.as_str() && &press.tab == tab)?;
        let page = press.left_page.clone()?;
        if press.shows_left_page == is_off_strip {
            return None;
        }
        press.shows_left_page = is_off_strip;
        Some(if is_off_strip { page } else { tab.clone() })
    })
}

pub fn switched_by_press_within(
    window: &str,
    tab: &TabId,
    within: std::time::Duration,
    point: gpui::Point<gpui::Pixels>,
) -> bool {
    SWITCH_PRESS.with(|press| {
        press.borrow().as_ref().is_some_and(|press| {
            let (dx, dy) = (
                crate::scale::points(point.x - press.point.x),
                crate::scale::points(point.y - press.point.y),
            );
            press.window == window
                && &press.tab == tab
                && motion_clock::since(press.at) < within
                && dx.hypot(dy) < TAB_CLICK_SLOP
        })
    })
}
