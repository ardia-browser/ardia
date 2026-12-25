use ardia_state::shortcuts::Platform;
use gpui::{App, Context, Decorations, Entity, ParentElement, Window};

use super::caption_buttons::{self, CloseWith};
use super::{client_frame, utility_captions};
use crate::look::Palette;

pub fn follow<V: 'static>(view: Entity<V>, window: &mut Window, cx: &mut App) -> Entity<V> {
    caption_buttons::set_desktop_layout(cx.button_layout());
    view.update(cx, |_, cx: &mut Context<V>| {
        cx.observe_button_layout_changed(window, |_, _, cx| {
            caption_buttons::set_desktop_layout(cx.button_layout());
            cx.notify();
        })
        .detach();
    });
    view
}

pub fn missing(window: &Window) -> bool {
    caption_buttons::platform() == Platform::Linux
        && matches!(window.window_decorations(), Decorations::Client { .. })
}

pub fn buttons_room(window: &Window) -> f32 {
    if !missing(window) {
        return 0.0;
    }
    let frame = caption_buttons::WindowFrame::of(window, window.is_fullscreen());
    utility_captions::corner_room(caption_buttons::platform(), frame)
}

pub fn draw<T: ParentElement>(root: T, p: &Palette, close: CloseWith, window: &mut Window) -> T {
    if !missing(window) {
        return client_frame::decorate(root, window);
    }
    let buttons = utility_captions::caption_buttons(
        ardia_theme::layout::lights::SETTINGS_CENTER,
        p,
        window,
        close,
    );
    client_frame::decorate(root.children(buttons), window)
}
