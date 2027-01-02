use std::cell::{Cell, RefCell};
use std::ops::Range;

use gpui::{
    App, Bounds, Div, FocusHandle, InteractiveElement, IntoElement, Pixels, ScrollHandle, Stateful,
    StatefulInteractiveElement, Styled, WeakFocusHandle, Window, WindowId, canvas, point,
};

use crate::primitives::controls::FOCUS_RING_WIDTH;
use crate::scale::px;

const SLOP: Pixels = gpui::px(0.5);

thread_local! {
    static SOUGHT: RefCell<Option<(WindowId, WeakFocusHandle)>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = ardia_ui, no_json, no_register)]
struct RevealFocus(Cell<Target>);

pub(crate) fn tab(scope: Option<&FocusHandle>, back: bool, window: &mut Window, cx: &mut App) {
    let before = window.focused(cx);
    match (scope, back) {
        (Some(scope), true) => window.focus_prev_in(scope, cx),
        (Some(scope), false) => window.focus_next_in(scope, cx),
        (None, true) => window.focus_prev(cx),
        (None, false) => window.focus_next(cx),
    }
    let landed = window.focused(cx);
    if landed == before {
        window.refresh();
    }
    let here = window.window_handle().window_id();
    SOUGHT.replace(landed.map(|focus| (here, focus.downgrade())));
}

pub(crate) fn tab_from(
    focus: &FocusHandle,
    event: &gpui::KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(back) = super::sheets::sheet_tab_back(&event.keystroke) else {
        return false;
    };
    let tabs_chrome = crate::platform::PlatformCapabilities::for_os(crate::platform::current(cx))
        .app_menu_button();
    if !tabs_chrome || !focus.is_focused(window) {
        return false;
    }
    cx.stop_propagation();
    tab(None, back, window, cx);
    true
}

pub(crate) fn probe() -> impl IntoElement {
    canvas(found, |_, _, _, _| {}).absolute().inset_0()
}

fn found(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some((_, sought)) = SOUGHT.with_borrow_mut(|sought| sought.take_if(|(id, _)| *id == here))
    else {
        return;
    };
    let Some(focus) = window.focused(cx).filter(|focus| sought == *focus) else {
        return;
    };
    let bounds = bounds.dilate(px(FOCUS_RING_WIDTH));
    let clip = window.surface_clip();
    window.defer(cx, move |window, cx| {
        if focus.is_focused(window) {
            let request = RevealFocus(Cell::new(Target { bounds, clip }));
            focus.dispatch_action(&request, window, cx);
        }
    });
}

pub(crate) fn follows_tab(
    element: Stateful<Div>,
    scroll: &ScrollHandle,
    top: Pixels,
    bottom: Pixels,
) -> Stateful<Div> {
    let handle = scroll.clone();
    element
        .track_scroll(scroll)
        .on_action(move |request: &RevealFocus, window, cx| {
            request.scroll(&handle, top, bottom, window);
            cx.propagate();
        })
}

impl RevealFocus {
    fn scroll(&self, scroll: &ScrollHandle, top: Pixels, bottom: Pixels, window: &mut Window) {
        let Target { mut bounds, clip } = self.0.get();
        let view = scroll.bounds();
        if escapes(clip, view) {
            return;
        }
        let offset = scroll.offset();
        let safe = view.top() + top..view.bottom() - bottom;
        let part = bounds.top()..bounds.bottom();
        let next = revealed(offset.y, scroll.max_offset().y, part, safe);
        if next != offset.y {
            scroll.set_offset(point(offset.x, next));
            bounds.origin.y += next - offset.y;
            window.refresh();
        }
        let bounds = bounds.intersect(&view);
        self.0.set(Target { bounds, clip });
    }
}

fn escapes(clip: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    !clip.is_empty()
        && (clip.left() < view.left() - SLOP
            || clip.top() < view.top() - SLOP
            || clip.right() > view.right() + SLOP
            || clip.bottom() > view.bottom() + SLOP)
}

fn revealed(offset: Pixels, max: Pixels, part: Range<Pixels>, view: Range<Pixels>) -> Pixels {
    let shift = axis_shift(part, view);
    if shift.abs() < SLOP {
        return offset;
    }
    (offset + shift).clamp(-max.max(Pixels::ZERO), Pixels::ZERO)
}

fn axis_shift(part: Range<Pixels>, view: Range<Pixels>) -> Pixels {
    let room = view.end - view.start;
    if room <= Pixels::ZERO {
        return Pixels::ZERO;
    }
    let before = view.start - part.start;
    let after = part.end - view.end;
    if before > Pixels::ZERO || part.end - part.start > room {
        before
    } else if after > Pixels::ZERO {
        -after
    } else {
        Pixels::ZERO
    }
}

#[cfg(test)]
#[path = "focus_reveal_tests.rs"]
mod tests;
