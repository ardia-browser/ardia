use crate::chrome_slots::{SlotId, shown_for};
use crate::msg::{MenuTarget, Msg};
use crate::window::browser_window::BrowserWindowView;
use gpui::{Context, Window};
use state::TabId;

pub(super) fn menu_slot(target: &MenuTarget) -> Option<(SlotId, Option<&str>)> {
    Some(match target {
        MenuTarget::App => (SlotId::MenusApp, None),
        MenuTarget::Profile | MenuTarget::LittleProfile => (SlotId::ProfileSwitcher, None),
        MenuTarget::Tab(id) => (SlotId::MenusTab, Some(id.as_str())),
        MenuTarget::Group(id) | MenuTarget::StripFolder(id) => {
            (SlotId::MenusGroup, Some(id.as_str()))
        }
        MenuTarget::Page(id) => (SlotId::MenusPage, Some(id.as_str())),
        MenuTarget::Reload(_)
        | MenuTarget::UrlBar(..)
        | MenuTarget::PaneToolbar(_)
        | MenuTarget::DownloadsButton
        | MenuTarget::Extensions
        | MenuTarget::ToolbarExtensions(..)
        | MenuTarget::SplitPane(_) => (SlotId::MenusToolbar, None),
        _ => return None,
    })
}

pub(crate) fn requires_window_menu(window: &str, target: &MenuTarget) -> bool {
    matches!(target, MenuTarget::Choices(..))
        || menu_slot(target).is_some_and(|(slot, key)| shown_for(slot, window, key))
}

impl BrowserWindowView {
    pub fn show_plugin_page_menu(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab().is_none_or(|active| active.id != tab) {
            return;
        }
        let target = MenuTarget::Page(tab);
        if requires_window_menu(self.window_id().as_str(), &target) {
            self.handle(
                Msg::Menu(Some((target, window.mouse_position()))),
                window,
                cx,
            );
        }
    }
}

use super::{Chrome, MENU_MARGIN, MENU_WIDTH, MenuEntry, MenuList};
use crate::scale::px;
use crate::window::caption_buttons::CornerRow;
use gpui::{
    Anchor, AnyElement, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    SharedString, Styled, anchored, deferred,
};

pub(super) fn takes_keyboard_focus(target: &MenuTarget) -> bool {
    matches!(
        target,
        MenuTarget::App | MenuTarget::PaneToolbar(_) | MenuTarget::Choices(..)
    )
}

pub(super) fn placed_menu(
    c: &Chrome,
    id: SharedString,
    entries: std::rc::Rc<Vec<MenuEntry>>,
    at: Point<Pixels>,
    takes_focus: bool,
    target: Option<&MenuTarget>,
) -> AnyElement {
    let layout = c.layout;
    let cornered = target == Some(&MenuTarget::App) && CornerRow::holds_menu(layout);
    let toolbar_bottom = CornerRow::of(layout).toolbar_bottom().filter(|_| cornered);
    let top = toolbar_bottom.unwrap_or(0.0);
    let inset = if cornered {
        [layout.width - layout.card.right(), top]
    } else {
        [0.0; 2]
    };
    let right = px(layout.card.right() - MENU_MARGIN);
    let below = toolbar_bottom.map_or(at.y, |bottom| at.y.max(px(bottom + MENU_MARGIN)));
    let (at, corner) = if cornered && at.x + px(MENU_WIDTH) > right {
        (gpui::point(right, below), Anchor::TopRight)
    } else {
        (gpui::point(at.x, below), Anchor::TopLeft)
    };
    let composed = target.is_some_and(|target| customized(c.window.id.as_str(), target));
    let body = MenuList {
        at,
        id,
        entries,
        p: *c.p,
        emit: c.emit.clone(),
        takes_focus,
        browser_owned: target.is_some(),
        inset,
        placement: target
            .filter(|target| {
                menu_slot(target).is_some_and(|(slot, key)| {
                    shown_for(slot, c.window.id.as_str(), key)
                        || crate::chrome_slots::inspection::inspecting(slot)
                })
            })
            .map(|target| (c.window.id.clone(), target.clone())),
    };
    let menu = anchored()
        .position(at)
        .anchor(corner)
        .snap_to_window_with_margin(px(MENU_MARGIN))
        .child(body);
    let menu = match toolbar_bottom.filter(|_| !composed) {
        Some(bottom) => gpui::div()
            .absolute()
            .left_0()
            .top(px(bottom))
            .w(px(c.layout.width))
            .h(px(c.layout.height - bottom))
            .overflow_hidden()
            .child(menu)
            .into_any_element(),
        None => menu.into_any_element(),
    };
    deferred(menu)
        .with_priority(crate::window::overlay_layers::MODAL_PRIORITY)
        .into_any_element()
}

pub(super) fn compose_menu(
    target: Option<&MenuTarget>,
    window: &str,
    stock: gpui::Div,
    focus: &gpui::FocusHandle,
) -> gpui::Div {
    let Some((slot, key)) = target.and_then(menu_slot) else {
        return stock;
    };
    gpui::div()
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(crate::chrome_slots::compose(slot, window, key, || {
            stock.track_focus(focus).into_any_element()
        }))
}

pub(super) fn stock_owns_keys(keys: &super::MenuKeys, window: &Window, cx: &gpui::App) -> bool {
    keys.stock.is_rendered(window)
        && (keys.focus.is_focused(window) || keys.stock.contains_focused(window, cx))
}

pub(super) fn focus_menu(
    keys: &gpui::Entity<super::MenuKeys>,
    emit: &crate::msg::Emit,
    browser_owned: bool,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if !keys.read(cx).focused {
        let focus = keys.read(cx).focus.clone();
        let watched = focus.clone();
        let emit = emit.clone();
        let blur = window.on_focus_out(&focus, cx, move |_, window, cx| {
            if watched.is_rendered(window) && !watched.contains_focused(window, cx) {
                emit.send(Msg::Menu(None), window, cx);
            }
        });
        keys.update(cx, |keys, _| {
            keys.focused = true;
            keys.blur = Some(blur);
        });
        if browser_owned {
            let window_id = window.window_handle().window_id();
            super::FOCUS_BACK.with_borrow_mut(|back| {
                back.insert(window_id, (focus.clone(), window.focused(cx)));
            });
        }
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }
}
