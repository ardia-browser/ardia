use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    App, Bounds, FocusHandle, Pixels, ScrollHandle, SharedString, WeakFocusHandle, Window, point,
};

use crate::scale::{points, px};

const SETTLE_SLOP: f32 = 0.5;

thread_local! {
    static LAST_FOCUSED: RefCell<HashMap<SharedString, WeakFocusHandle>> =
        RefCell::new(HashMap::new());
}

pub(super) fn forget(key: &SharedString) {
    LAST_FOCUSED.with(|seen| seen.borrow_mut().remove(key));
}

pub(super) fn retain(keep: impl Fn(&SharedString) -> bool) {
    LAST_FOCUSED.with(|seen| seen.borrow_mut().retain(|key, _| keep(key)));
}

fn focus_scroll_offset(
    view: Bounds<Pixels>,
    focused: Bounds<Pixels>,
    scroll_top: f32,
    max_scroll: f32,
    inset: f32,
) -> Option<f32> {
    let view_top = points(view.origin.y);
    let view_height = points(view.size.height);
    if view_height <= 0.0 {
        return None;
    }
    let item_top = points(focused.origin.y);
    let item_height = points(focused.size.height);
    let item_bottom = item_top + item_height;
    let margin = inset.clamp(0.0, (view_height - item_height).max(0.0) / 2.0);
    let safe_top = view_top + margin;
    let safe_bottom = view_top + view_height - margin;
    let delta = if item_height >= view_height || item_top < safe_top {
        item_top - safe_top
    } else if item_bottom > safe_bottom {
        item_bottom - safe_bottom
    } else {
        return None;
    };
    let next = (scroll_top + delta).clamp(0.0, max_scroll.max(0.0));
    ((next - scroll_top).abs() > SETTLE_SLOP).then_some(next)
}

fn reveal_focused(scroll: &ScrollHandle, focused: Bounds<Pixels>, inset: f32) -> bool {
    let offset = scroll.offset();
    let scroll_top = -points(offset.y);
    let max = points(scroll.max_offset().y).max(0.0);
    let Some(next) = focus_scroll_offset(scroll.bounds(), focused, scroll_top, max, inset) else {
        return false;
    };
    scroll.set_offset(point(offset.x, px(-next)));
    true
}

pub(crate) fn follow_focus(
    key: &str,
    scroll: &ScrollHandle,
    scope: &FocusHandle,
    inset: f32,
    window: &Window,
    cx: &App,
) -> bool {
    let focused = window
        .focused(cx)
        .filter(|handle| handle != scope && scope.contains(handle, window));
    let key = SharedString::from(key.to_owned());
    let Some(handle) = focused else {
        LAST_FOCUSED.with(|seen| seen.borrow_mut().remove(&key));
        return false;
    };
    let already_seen =
        LAST_FOCUSED.with(|seen| seen.borrow().get(&key).is_some_and(|last| last == &handle));
    if already_seen {
        return false;
    }
    if points(scroll.bounds().size.height) <= 0.0 {
        return false;
    }
    let Some(bounds) = window.focused_bounds() else {
        return false;
    };
    LAST_FOCUSED.with(|seen| {
        seen.borrow_mut().insert(key, handle.downgrade());
    });
    reveal_focused(scroll, bounds, inset)
}

#[cfg(test)]
mod tests {
    use super::focus_scroll_offset;
    use gpui::{Bounds, point};

    #[test]
    fn focus_scroll_offset_reveals_controls_below_and_above_the_fold() {
        crate::scale::set(1.0);
        let rect = |y: f32, h: f32| {
            Bounds::new(
                point(gpui::px(0.0), gpui::px(y)),
                gpui::size(gpui::px(200.0), gpui::px(h)),
            )
        };
        let view = rect(100.0, 400.0);
        assert_eq!(
            focus_scroll_offset(view, rect(200.0, 32.0), 50.0, 1000.0, 12.0),
            None
        );
        assert_eq!(
            focus_scroll_offset(view, rect(520.0, 32.0), 0.0, 1000.0, 12.0),
            Some(64.0)
        );
        assert_eq!(
            focus_scroll_offset(view, rect(60.0, 32.0), 200.0, 1000.0, 12.0),
            Some(148.0)
        );
        assert_eq!(
            focus_scroll_offset(view, rect(520.0, 32.0), 980.0, 1000.0, 12.0),
            Some(1000.0)
        );
        assert_eq!(
            focus_scroll_offset(view, rect(60.0, 32.0), 20.0, 1000.0, 12.0),
            Some(0.0)
        );
        assert_eq!(
            focus_scroll_offset(rect(100.0, 0.0), rect(520.0, 32.0), 0.0, 1000.0, 12.0),
            None
        );
    }
}
