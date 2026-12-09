#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FolderItem {
    pub id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FolderListing {
    pub items: Vec<FolderItem>,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SyncFolderError {
    #[error("the folder is unavailable")]
    Unavailable,
    #[error("not found")]
    NotFound,
    #[error("another device is writing")]
    Conflict,
    #[error("too large")]
    TooLarge,
    #[error("unexpected folder error")]
    Unexpected,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SyncFolderError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unexpected
    }
}

#[uniffi::export(rust, foreign)]
pub trait SyncFolder: Send + Sync {
    fn read(&self, scope: String, known: Vec<String>) -> Result<FolderListing, SyncFolderError>;
    fn write(&self, scope: String, payload: Vec<u8>) -> Result<String, SyncFolderError>;
    fn remove(&self, scope: String, ids: Vec<String>) -> Result<(), SyncFolderError>;
}
