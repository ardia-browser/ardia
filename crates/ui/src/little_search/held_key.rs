use gpui::{AnyWindowHandle, App, Subscription};

pub(super) fn ignore_key_held_since_before(bar: AnyWindowHandle, cx: &mut App) -> Subscription {
    let mut held_since_before = true;
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() != bar || event.keystroke.is_modifier_key() {
            return;
        }
        held_since_before &= gpui::key_certainly_repeats();
        if held_since_before {
            cx.stop_propagation();
        }
    })
}
