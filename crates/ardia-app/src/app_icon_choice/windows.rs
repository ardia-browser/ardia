use std::path::PathBuf;

use ardia_state::persistence::DataDir;

use super::PreparedIcon;

pub(super) fn prepare(source: &image::RgbaImage, dir: Option<&DataDir>, id: &str) -> PreparedIcon {
    let taskbar = dir.and_then(|dir| super::taskbar::write(dir, id, source));
    PreparedIcon {
        image: super::window_icon(source),
        taskbar_failed: dir.is_some() && taskbar.is_none(),
        taskbar,
    }
}

pub(super) fn show_on_taskbar(file: Option<PathBuf>) {
    gpui_platform::windows_use_taskbar_icon_file(file);
}
