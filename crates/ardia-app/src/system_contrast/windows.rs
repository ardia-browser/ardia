use std::sync::Weak;

use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
};

use crate::coordinator::{AppCoordinator, ShellEffect};

pub(crate) fn display_options() -> ardia_ui::look::DisplayOptions {
    let mut settings = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            (&raw mut settings).cast(),
            0,
        )
    };
    let contrast = read != 0 && settings.dwFlags & HCF_HIGHCONTRASTON != 0;
    ardia_ui::look::DisplayOptions {
        increase_contrast: contrast,
        reduce_transparency: contrast,
    }
}

pub(crate) fn reduce_motion() -> bool {
    let mut animations = 1i32;
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut animations).cast(),
            0,
        )
    };
    read != 0 && animations == 0
}

pub(crate) fn observe(cx: &gpui::App, weak: Weak<AppCoordinator>) {
    cx.on_system_settings_changed(move || {
        if let Some(app) = weak.upgrade() {
            app.effect(ShellEffect::DisplayOptions(display_options()));
            app.effect(ShellEffect::SystemReduceMotion(reduce_motion()));
        }
    });
}
