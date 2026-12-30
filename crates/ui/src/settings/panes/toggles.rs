use gpui::{AnyElement, SharedString, div, prelude::*};

use super::toggle_label;
use crate::msg::Msg;
use crate::primitives::controls::Toggle;
use crate::settings::{DailyCountSave, SettingsWindowView};

pub(super) fn daily_count(view: &SettingsWindowView) -> AnyElement {
    let enabled = view.host.daily_count_enabled();
    let busy = view.daily_count_save == DailyCountSave::Saving;
    toggle_in(
        view,
        "dailyCount",
        enabled == Some(true),
        busy || enabled.is_none(),
        None,
        |on| Msg::Command(SharedString::from(format!("settings:dailyCount:{on}"))),
    )
}

pub(super) fn toggle_in(
    view: &SettingsWindowView,
    key: &'static str,
    on: bool,
    disabled: bool,
    observed_control: Option<u16>,
    msg: impl Fn(bool) -> Msg + 'static,
) -> AnyElement {
    let emit = view.emit.clone();
    div()
        .debug_selector(move || format!("toggle:{key}"))
        .child(
            Toggle::new(
                SharedString::from(format!("toggle:{key}")),
                on,
                &view.look.p,
            )
            .label(toggle_label(key))
            .asks_first(key == "dailyCount")
            .observed_control(observed_control)
            .disabled(disabled)
            .on_toggle(move |value, window, cx| emit.send(msg(value), window, cx)),
        )
        .into_any_element()
}
