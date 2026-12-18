use super::*;

pub(super) fn kind_by_content_type(extension: &str) -> Option<FileMediaKind> {
    kind_from_table(extension)
}

pub(super) fn added_to_folder_ms(_: &Path) -> Option<i64> {
    None
}

pub(super) fn real_path_of(_: &std::fs::File) -> Option<PathBuf> {
    None
}

pub(super) fn open_regular_file(_: &Path) -> bool {
    log::info!("opening Library files isn't supported here yet");
    false
}
