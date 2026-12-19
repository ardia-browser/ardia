use super::*;

impl MockUiHost {
    pub fn folder_watches(&self) -> Vec<std::path::PathBuf> {
        self.recorded
            .lock()
            .folder_watches
            .iter()
            .map(|(_, folder)| folder.clone())
            .collect()
    }

    pub fn folder_files_opened(&self) -> Vec<std::path::PathBuf> {
        self.recorded.lock().folder_files_opened.clone()
    }

    pub fn thumbnail_asks(&self) -> Vec<(std::path::PathBuf, u32, bool)> {
        self.recorded.lock().thumbnail_asks.clone()
    }

    pub fn forgotten_thumbnails(&self) -> Vec<Option<Vec<std::path::PathBuf>>> {
        self.recorded.lock().thumbnails_forgotten.clone()
    }

    pub fn ephemeral_thumbnails_forgotten(&self) -> usize {
        self.recorded.lock().ephemeral_thumbnails_forgotten
    }

    pub fn stage_folder_media(
        &self,
        folder: &std::path::Path,
        listing: crate::host::FolderListing,
    ) {
        self.recorded
            .lock()
            .staged
            .folder_media
            .insert(folder.to_path_buf(), Arc::new(listing));
    }
}
