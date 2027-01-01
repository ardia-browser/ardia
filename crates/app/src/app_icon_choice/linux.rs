use std::path::PathBuf;

use state::persistence::DataDir;

use super::PreparedIcon;

pub(super) fn prepare(
    source: &image::RgbaImage,
    _dir: Option<&DataDir>,
    _id: &str,
) -> PreparedIcon {
    PreparedIcon {
        image: super::window_icon(source),
        taskbar: None,
        taskbar_failed: false,
    }
}

pub(super) fn show_on_taskbar(_file: Option<PathBuf>, _custom: bool) {}
