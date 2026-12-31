use std::sync::Arc;

use state::persistence::DataDir;

use super::{PreparedIcon, TaskbarIcon};

pub(super) fn prepare(
    image: Arc<image::RgbaImage>,
    _dir: Option<&DataDir>,
    _id: &str,
) -> PreparedIcon {
    PreparedIcon {
        image,
        taskbar: None,
        taskbar_failed: false,
    }
}

pub(super) fn show_on_taskbar(taskbar: TaskbarIcon) {
    if let TaskbarIcon::Custom(path) = taskbar {
        let _ = path;
    }
}
