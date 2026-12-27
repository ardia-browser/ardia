use std::path::PathBuf;

use ardia_state::persistence::DataDir;

pub(super) fn file_name(id: &str) -> String {
    format!("app-icon-{id}.ico")
}

pub(super) fn write(dir: &DataDir, id: &str, source: &image::RgbaImage) -> Option<PathBuf> {
    let bytes = crate::app_icon_choice::icon_file(source)?;
    let name = file_name(id);
    dir.write_atomic(&name, &bytes)
        .inspect_err(|problem| {
            log::warn!("[app-icon] couldn't save the {id} taskbar icon: {problem}");
        })
        .ok()?;
    dir.path(&name).ok()
}
