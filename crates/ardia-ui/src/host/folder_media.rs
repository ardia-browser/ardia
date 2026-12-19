use super::*;

pub const FOLDER_MEDIA_LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileMediaKind {
    Image,
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderStatus {
    Ok,
    Denied,
    Missing,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderFile {
    pub path: std::path::PathBuf,
    pub name: String,
    pub size: u64,
    pub added_ms: i64,
    pub modified_ms: i64,
    pub kind: FileMediaKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderListing {
    pub status: FolderStatus,
    pub files: Vec<FolderFile>,
    pub truncated: bool,
}

impl FolderListing {
    pub fn with_status(status: FolderStatus) -> FolderListing {
        FolderListing {
            status,
            files: Vec::new(),
            truncated: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FolderWatchToken(pub u64);

#[derive(Clone, Debug)]
pub enum ThumbAsk {
    Unsupported,
    Pending,
    Ready(Arc<gpui::RenderImage>),
    Failed,
}
