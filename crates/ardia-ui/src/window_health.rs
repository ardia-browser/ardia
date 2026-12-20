use std::time::Duration;

use ardia_profile::expect::{self, Kind, PlatformFocus, Presenting, Surface, Token};
use gpui::{AnyWindowHandle, App, Window};

const REFRESH_AHEAD_OF_DEADLINE: Duration = Duration::from_millis(50);

pub fn window_number(window: &Window) -> u64 {
    window.window_handle().window_id().as_u64()
}

pub fn refresh(window: &Window) {
    let platform = window.presentation_health();
    let active = window.is_window_active();
    expect::update_health(window_number(window), |health| {
        health.platform = PlatformFocus {
            key: platform.key,
            main: platform.main,
            visible: platform.on_screen,
        };
        health.presenting = Presenting {
            display_link_attached: platform.display_link_attached,
            drawables_parked: platform.drawables_parked,
            pending_presents: platform.pending_presents,
        };
        health.focus.gpui_active = active;
    });
}

pub fn refresh_all(cx: &mut App) {
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, _| refresh(window));
    }
}

pub fn expect_in(handle: AnyWindowHandle, kind: Kind, cx: &mut App) -> Option<Token> {
    let window = handle.window_id().as_u64();
    let category = expect::category_of(window)?;
    let token = expect::expect(kind, Surface { category, window })?;
    refresh_before_deadline(handle, kind, cx);
    Some(token)
}

pub fn refresh_before_deadline(handle: AnyWindowHandle, kind: Kind, cx: &mut App) {
    let lead = Duration::from_nanos(kind.deadline_ns()).saturating_sub(REFRESH_AHEAD_OF_DEADLINE);
    let timer = cx.background_executor().timer(lead);
    cx.spawn(async move |cx| {
        timer.await;
        cx.update(|cx| {
            let _ = handle.update(cx, |_, window, _| refresh(window));
        });
    })
    .detach();
}
