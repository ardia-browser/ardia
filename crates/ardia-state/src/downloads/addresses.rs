use super::{Download, DownloadList, is_engine_download_id};
use std::sync::Arc;

impl Download {
    pub fn address_cleared(&self) -> bool {
        self.url.is_empty()
    }

    pub fn keep_address_cleared(&mut self, shown: Option<&Download>) {
        if shown.is_some_and(Download::address_cleared) {
            self.url.clear();
        }
    }
}

impl DownloadList {
    pub fn clear_addresses(&mut self, cleared: impl Fn(&Download) -> bool) -> usize {
        let mut count = 0;
        for row in &mut self.items {
            if row.address_cleared() || row.is_private() || !cleared(row) {
                continue;
            }
            Arc::make_mut(row).url.clear();
            count += 1;
            if is_engine_download_id(row.id.as_str()) {
                self.engine_removals
                    .insert(row.id.to_string(), row.profile.clone().unwrap_or_default());
            }
        }
        count
    }
}
