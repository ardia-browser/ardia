use super::*;
use crate::sidebar::strip_drag::{SlotKind, StripSpot, is_pinned};

#[derive(Clone)]
pub(super) struct StripGroupDrag;

pub(super) fn lift_group(
    header: gpui::Stateful<gpui::Div>,
    c: &Chrome,
    group: &GroupId,
) -> gpui::Stateful<gpui::Div> {
    let window_id = c.window.id.clone();
    let slot = TabId::new(format!("group:{group}"));
    header.on_drag(StripGroupDrag, move |_, grab, window, cx| {
        crate::sidebar::strip_drag::begin_local(
            &window_id,
            &slot,
            Vec::new(),
            crate::scale::logical_point(window.mouse_position()),
            crate::scale::points(grab.x),
        );
        cx.new(|_| DockGhost {
            window: window_id.to_string(),
            window_id: window_id.clone(),
            inner: None,
        })
    })
}

pub(super) fn group_backing(c: &Chrome, width: f32, group: AnyElement) -> AnyElement {
    div()
        .relative()
        .debug_selector(|| "strip-dragged-group".into())
        .child(
            div()
                .absolute()
                .left(px(GROUP_MARGIN_LEFT))
                .top(px(ITEM_TOP))
                .w(px(width))
                .h(px(ITEM_HEIGHT))
                .rounded(px(tab_radius()))
                .bg(hsla(c.look.theme.window_tint[0])),
        )
        .child(group)
        .into_any_element()
}

pub(super) fn group_commit(
    window_id: &WindowId,
    emit: &crate::msg::Emit,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    let Some(drop) = crate::sidebar::strip_drag::take_local_drop(window_id, motion_clock::now())
    else {
        return;
    };
    window.refresh();
    let (Some(from), StripSpot::Move(to), true) = (drop.from, drop.spot, drop.has_moved) else {
        return;
    };
    let SlotKind::Group { id, .. } = &drop.slots[from].kind else {
        return;
    };
    let before = drop
        .slots
        .iter()
        .filter(|slot| slot.key != drop.slots[from].key)
        .nth(to);
    let pinned = before.is_some_and(is_pinned);
    let before = before.and_then(|slot| slot.tabs.first().cloned());
    emit.send(
        Msg::Store(Action::MoveGroup {
            group: id.clone(),
            before,
            pinned,
            parent: None,
        }),
        window,
        cx,
    );
}
