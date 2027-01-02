use gpui::accesskit::Action;
use gpui::{AnyElement, Div, Stateful, prelude::*};
use state::tabs::Tab;

use crate::msg::Msg;
use crate::primitives::a11y::Accessible;
use crate::window::chrome::Chrome;

pub(crate) fn spoken_tab(row: Stateful<Div>, c: &Chrome, tab: &Tab) -> Stateful<Div> {
    let emit = c.emit.clone();
    let id = tab.id.clone();
    let title = crate::sidebar::tab_row::shown_title(c, tab);
    row.a11y_tab(title, c.is_active(&tab.id))
        .on_a11y_action(Action::Click, move |_, window, cx| {
            emit.send(
                Msg::PickTab {
                    tab: id.clone(),
                    toggle: false,
                    range: false,
                },
                window,
                cx,
            );
        })
}

pub(crate) fn tab_pick_through(c: &Chrome, tab: &Tab) -> AnyElement {
    let emit = c.emit.clone();
    let id = tab.id.clone();
    let key = c.window.id.as_str().to_owned();
    crate::window::browser_window::overlay_catcher::tab_press_through(
        c.window.id.clone(),
        move |_, window, cx| {
            crate::sidebar::hover_card::dismiss(&key, window, cx);
            emit.send(
                Msg::PickTab {
                    tab: id.clone(),
                    toggle: false,
                    range: false,
                },
                window,
                cx,
            );
        },
    )
}
