use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Size, Styled, Window, canvas, deferred, div, point, prelude::*,
};
use state::WindowId;

use crate::msg::{Emit, Msg};

thread_local! {
    static PRESSING_OUTSIDE: Cell<bool> = const { Cell::new(false) };
    static PENDING_TAB_PASS: RefCell<Option<(WindowId, u64)>> = const { RefCell::new(None) };
}

pub(super) fn pressing_outside() -> bool {
    PRESSING_OUTSIDE.with(Cell::get)
}

fn arm_tab_pass(window: &WindowId, serial: u64) {
    PENDING_TAB_PASS.with(|pending| *pending.borrow_mut() = Some((window.clone(), serial)));
}

fn take_tab_pass(window: &WindowId, serial: u64) -> bool {
    PENDING_TAB_PASS.with(|pending| {
        pending
            .borrow_mut()
            .take_if(|(id, at)| id == window && *at == serial)
            .is_some()
    })
}

pub(crate) fn forget_window(window: &WindowId) {
    PENDING_TAB_PASS.with(|pending| {
        let _ = pending.borrow_mut().take_if(|(id, _)| id == window);
    });
}

fn close_on_press(emit: &Emit, window: &mut Window, cx: &mut App) {
    PRESSING_OUTSIDE.with(|pressing| pressing.set(true));
    emit.send(Msg::CloseOverlays, window, cx);
    PRESSING_OUTSIDE.with(|pressing| pressing.set(false));
}

pub(super) fn tab_pass_fallback(window_id: WindowId, emit: Emit) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && take_tab_pass(&window_id, window.mouse_down_serial())
                {
                    close_on_press(&emit, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

pub(crate) fn tab_press_through(
    window_id: WindowId,
    on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && !event.modifiers.modified()
                    && hitbox.should_handle_scroll(window)
                    && take_tab_pass(&window_id, window.mouse_down_serial())
                {
                    cx.stop_propagation();
                    on_press(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub(super) struct OverlayCatcher {
    pub(super) window_id: WindowId,
    pub(super) emit: Emit,
    pub(super) occludes: bool,
    pub(super) pass_tabs: bool,
    pub(super) closes_popover: bool,
    pub(super) viewport: Size<Pixels>,
    pub(super) toolbar_controls: Vec<Bounds<Pixels>>,
}

fn subtract(area: Bounds<Pixels>, opening: &Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    if !area.intersects(opening) {
        return vec![area];
    }
    let hole = area.intersect(opening);
    let middle_left = point(area.left(), hole.top());
    let middle_right = point(area.right(), hole.bottom());
    [
        Bounds::from_corners(area.origin, point(area.right(), hole.top())),
        Bounds::from_corners(middle_left, point(hole.left(), hole.bottom())),
        Bounds::from_corners(point(hole.right(), hole.top()), middle_right),
        Bounds::from_corners(point(area.left(), hole.bottom()), area.bottom_right()),
    ]
    .into_iter()
    .filter(|bounds| !bounds.is_empty())
    .collect()
}

impl OverlayCatcher {
    pub(super) fn render(self) -> impl IntoElement {
        let Self {
            window_id,
            emit,
            occludes,
            pass_tabs,
            closes_popover,
            viewport,
            toolbar_controls,
        } = self;
        let surface = |id: gpui::ElementId| {
            let left_window = window_id.clone();
            let left_emit = emit.clone();
            let right_emit = emit.clone();
            div()
                .id(id)
                .absolute()
                .when(occludes, |this| this.occlude())
                .when(!occludes, |this| {
                    this.block_mouse_except_scroll().on_scroll(|event, _, _| {
                        if event.gesture_phase == gpui::ScrollPhase::Began {
                            telemetry::counts::count("command_bar_swipes_through");
                        }
                    })
                })
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if pass_tabs && !event.modifiers.modified() {
                        arm_tab_pass(&left_window, window.mouse_down_serial());
                        return;
                    }
                    if closes_popover {
                        telemetry::counts::count("popover_press_closes");
                    }
                    close_on_press(&left_emit, window, cx);
                })
                .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                    close_on_press(&right_emit, window, cx);
                })
        };
        let catcher = if toolbar_controls.is_empty() {
            surface("overlay-catcher".into())
                .inset_0()
                .into_any_element()
        } else {
            let regions = toolbar_controls.iter().fold(
                vec![Bounds::new(Default::default(), viewport)],
                |areas, opening| {
                    areas
                        .into_iter()
                        .flat_map(|area| subtract(area, opening))
                        .collect()
                },
            );
            div()
                .id("overlay-catcher")
                .absolute()
                .inset_0()
                .children(regions.into_iter().enumerate().map(|(index, bounds)| {
                    surface(index.into())
                        .left(bounds.origin.x)
                        .top(bounds.origin.y)
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                }))
                .into_any_element()
        };
        deferred(catcher).with_priority(crate::window::overlay_layers::OVERLAY_CATCHER_PRIORITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_pass_token_is_scoped_to_one_window_and_press_serial() {
        let first = WindowId::new("w-pass-1");
        let second = WindowId::new("w-pass-2");
        arm_tab_pass(&first, 7);
        assert!(!take_tab_pass(&second, 7));
        assert!(!take_tab_pass(&first, 8));
        assert!(take_tab_pass(&first, 7));
        assert!(!take_tab_pass(&first, 7));

        arm_tab_pass(&first, 9);
        forget_window(&first);
        assert!(!take_tab_pass(&first, 9));
    }
}
