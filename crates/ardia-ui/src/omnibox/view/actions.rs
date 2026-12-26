use super::layout::Footer;
use super::{COMPACT_PAD, Icon, PillButton, SharedString, Styled};
use ardia_theme::tokens::popover_width;
use gpui::{
    Anchor, AnyElement, IntoElement, MouseButton, ParentElement, anchored, deferred, div,
    prelude::*,
};

use crate::msg::Msg;
use crate::omnibox::row_actions::RowActionsMsg;
use crate::omnibox::{CommandPanel, PanelMsg};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{MenuRow, popover};
use crate::scale::px;
use crate::window::chrome::Chrome;

const GAP: f32 = 8.0;

pub(super) fn menu(c: &Chrome, panel: &CommandPanel) -> Option<AnyElement> {
    let state = panel
        .row_actions
        .as_ref()
        .filter(|_| panel.actions_open())?;
    let send = |msg| {
        let emit = c.emit.clone();
        move |window: &mut gpui::Window, cx: &mut gpui::App| {
            emit.send(Msg::Panel(PanelMsg::RowActions(msg)), window, cx)
        }
    };
    let rows = panel
        .row_action_list()
        .into_iter()
        .enumerate()
        .map(|(at, action)| {
            let (hover, run) = (
                send(RowActionsMsg::Hover(at)),
                send(RowActionsMsg::Run(action)),
            );
            div()
                .id(("command-row-action-hover", at))
                .debug_selector(move || format!("command-row-action-{at}"))
                .on_hover(move |over, window, cx| {
                    if *over {
                        hover(window, cx);
                    }
                })
                .child(
                    MenuRow::new(("command-row-action", at), action.title(), c.p)
                        .icon(action.icon())
                        .when_some(panel.row_action_keys(action, c.state), |item, keys| {
                            item.trailing(keys)
                        })
                        .selected(at == state.selected)
                        .on_click(move |_, window, cx| run(window, cx)),
                )
        });
    let body = popover("command-row-actions", c.p.glass, popover_width::S, c.p)
        .debug_selector(|| "command-row-actions".into())
        .a11y(Role::Menu, crate::i18n::t("Actions"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(rows);
    let close = send(RowActionsMsg::Close);
    let catcher = div()
        .id("command-row-actions-catcher")
        .absolute()
        .size(px(100_000.))
        .left(px(-50_000.))
        .top(px(-50_000.))
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| close(window, cx));
    let placed = anchored()
        .anchor(Anchor::TopRight)
        .snap_to_window_with_margin(gpui::px(GAP))
        .child(body);
    Some(
        div()
            .absolute()
            .right_0()
            .bottom(px(-GAP))
            .child(deferred(catcher).with_priority(2))
            .child(deferred(placed).with_priority(3))
            .into_any_element(),
    )
}

pub(super) fn title(c: &Chrome) -> SharedString {
    let label = crate::i18n::t("Actions");
    let command = ardia_state::commands::Command::ShowActions;
    match crate::keybindings::hint(c.state, command.id()) {
        Some(keys) => format!("{label}  {keys}").into(),
        None => label.into(),
    }
}

pub(super) fn chip(c: &Footer, title: SharedString, offered: bool, compact: bool) -> AnyElement {
    let emit = c.emit.clone();
    div()
        .flex_none()
        .mr(px(COMPACT_PAD))
        .child(
            PillButton::bar("command-actions", title, &c.look)
                .selector("command-actions")
                .leading(Icon::Ellipsis)
                .icon_only(compact)
                .disabled(!offered)
                .on_click(move |_, window, cx| {
                    emit.send(
                        Msg::Panel(PanelMsg::RowActions(RowActionsMsg::Toggle)),
                        window,
                        cx,
                    )
                }),
        )
        .into_any_element()
}
