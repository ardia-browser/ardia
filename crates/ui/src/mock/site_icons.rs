use std::sync::Arc;

use gpui::RenderImage;
use state::ProfileId;

use super::MockUiHost;
use crate::primitives::favicon::{Favicon, SiteIcons};

impl MockUiHost {
    pub fn set_page_favicon_address(&self, page: &str, icon: &str) {
        let (page, icon) = (page.to_owned(), icon.to_owned());
        let mut recorded = self.recorded.lock();
        recorded.page_favicon_addresses.insert(page, icon);
    }
}

impl SiteIcons for MockUiHost {
    fn extension_favicon(&self, _: &ProfileId, id: &str, icon: Option<&str>) -> Option<Favicon> {
        let recorded = self.recorded.lock();
        icon.and_then(|icon| recorded.favicons.get(icon))
            .or_else(|| recorded.favicons.get(id))
            .cloned()
            .map(Favicon::Image)
    }

    fn page_favicon_at(&self, _: &ProfileId, page: &str, icon: &str) -> Option<Arc<RenderImage>> {
        let recorded = self.recorded.lock();
        let address = recorded.page_favicon_addresses.get(page);
        let image = recorded.page_favicons.get(page)?;
        address
            .is_none_or(|address| address == icon)
            .then(|| Arc::clone(image))
    }
}
