use std::sync::Arc;

use ardia_state::tabs::Tab;
use ardia_state::{Action, BrowserState, TabId, WindowId};
use gpui::{InteractiveElement, MouseButton};

use super::with_panel;
use crate::msg::Msg;
use crate::window::chrome::Chrome;

#[derive(Clone, Debug, PartialEq)]
enum MiddleTarget {
    Folder(String),
    Member(TabId),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MiddlePress {
    pub(super) window: WindowId,
    target: MiddleTarget,
}

pub(super) fn forget_member_press(ui: &mut super::FolderPanelUi, window: &WindowId) {
    if ui.middle_press.as_ref().is_some_and(|pressed| {
        &pressed.window == window && matches!(pressed.target, MiddleTarget::Member(_))
    }) {
        ui.middle_press = None;
    }
}

pub(crate) fn loaded_members(state: &BrowserState, members: &[Arc<Tab>]) -> Vec<TabId> {
    members
        .iter()
        .filter(|tab| !ardia_state::pin_share::is_page_unloaded(state, &tab.id))
        .filter(|tab| crate::popovers::menu_items::top_app_unloads(state, tab))
        .map(|tab| tab.id.clone())
        .collect()
}

fn pages_of(state: &BrowserState, member: &TabId) -> Vec<TabId> {
    let pages = ardia_state::pin_share::open_pages(state, member);
    if pages.is_empty() {
        vec![member.clone()]
    } else {
        pages
    }
}

pub(crate) fn unload_members(state: &BrowserState, loaded: &[TabId]) -> Action {
    let mut tabs: Vec<TabId> = Vec::new();
    for page in loaded.iter().flat_map(|member| pages_of(state, member)) {
        if !tabs.contains(&page) {
            tabs.push(page);
        }
    }
    Action::CloseTabs {
        tabs,
        last_closes_window: false,
    }
}

fn middle_click<E: InteractiveElement>(
    this: E,
    c: &Chrome,
    target: MiddleTarget,
    msg: Option<Msg>,
) -> E {
    let pressed = MiddlePress {
        window: c.window.id.clone(),
        target,
    };
    let (released, cancelled) = (pressed.clone(), pressed.clone());
    let emit = c.emit.clone();
    this.on_mouse_down(MouseButton::Middle, move |_, _, _| {
        with_panel(|ui| ui.middle_press = Some(pressed.clone()))
    })
    .on_mouse_up(MouseButton::Middle, move |_, window, cx| {
        let paired = with_panel(|ui| ui.middle_press.take()).as_ref() == Some(&released);
        if paired && let Some(msg) = &msg {
            emit.send(msg.clone(), window, cx);
        }
    })
    .on_mouse_up_out(MouseButton::Middle, move |_, _, _| {
        with_panel(|ui| {
            if ui.middle_press.as_ref() == Some(&cancelled) {
                ui.middle_press = None;
            }
        })
    })
}

pub(super) fn middle_closes_member<E: InteractiveElement>(this: E, c: &Chrome, tab: &Tab) -> E {
    let held_elsewhere = pages_of(c.state, &tab.id).len() > 1;
    let close = if held_elsewhere {
        Msg::Store(unload_members(c.state, std::slice::from_ref(&tab.id)))
    } else {
        Msg::CloseTab(tab.id.clone())
    };
    middle_click(this, c, MiddleTarget::Member(tab.id.clone()), Some(close))
}

pub(crate) fn middle_unloads<E: InteractiveElement>(
    this: E,
    c: &Chrome,
    folder: &str,
    members: &[Arc<Tab>],
) -> E {
    let loaded = loaded_members(c.state, members);
    let unload = (!loaded.is_empty()).then(|| Msg::Store(unload_members(c.state, &loaded)));
    middle_click(this, c, MiddleTarget::Folder(folder.to_owned()), unload)
}
