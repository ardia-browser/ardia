use super::*;

const IMAGE_EXTENSIONS: [&str; 14] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg",
    "ico", "jxl",
];
const VIDEO_EXTENSIONS: [&str; 12] = [
    "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg", "3gp", "ogv", "flv",
];
const AUDIO_EXTENSIONS: [&str; 15] = [
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "aif", "aiff", "wma", "mid", "midi",
    "caf", "alac",
];

fn kind_from_table(extension: &str) -> Option<FileMediaKind> {
    let lower = extension.to_ascii_lowercase();
    let lower = lower.as_str();
    if IMAGE_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Video)
    } else if AUDIO_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Audio)
    } else {
        None
    }
}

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
