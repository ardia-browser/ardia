#[cfg(windows)]
pub(crate) use crate::platform::windows_contrast::{display_options, observe};

#[cfg(not(windows))]
pub(crate) fn display_options() -> ardia_ui::look::DisplayOptions {
    ardia_ui::look::DisplayOptions {
        increase_contrast: false,
        reduce_transparency: false,
    }
}

pub(crate) fn reduce_motion() -> bool {
    false
}

#[cfg(not(windows))]
pub(crate) fn observe(
    _: &mut gpui::App,
    weak: std::sync::Weak<crate::coordinator::AppCoordinator>,
) {
    crate::platform::observe_contrast(weak);
}
