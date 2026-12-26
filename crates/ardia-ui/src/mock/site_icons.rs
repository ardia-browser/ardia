use std::sync::Arc;

use ardia_state::ProfileId;
use gpui::RenderImage;

use super::MockUiHost;
use crate::primitives::favicon::SiteIcons;
use crate::window::icon_reads::{IconKey, note_icon_read};

impl MockUiHost {
    pub fn set_page_favicon_address(&self, page: &str, icon: &str) {
        let (page, icon) = (page.to_owned(), icon.to_owned());
        let mut recorded = self.recorded.lock();
        recorded.page_favicon_addresses.insert(page, icon);
    }
}

impl SiteIcons for MockUiHost {
    fn page_favicon_at(&self, _: &ProfileId, page: &str, icon: &str) -> Option<Arc<RenderImage>> {
        note_icon_read(IconKey::of_page(page));
        let recorded = self.recorded.lock();
        let address = recorded.page_favicon_addresses.get(page);
        let image = recorded.page_favicons.get(page)?;
        address
            .is_none_or(|address| address == icon)
            .then(|| Arc::clone(image))
    }
}
