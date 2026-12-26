use std::cell::RefCell;

use super::{BoundedLru, Favicon, favicon_from_rgba};

const IMAGE_FAVICONS_KEPT: usize = 128;
const IMAGE_FAVICON_SIDE: u32 = 64;

thread_local! {
    static IMAGE_FAVICONS: RefCell<BoundedLru<u64, Option<Favicon>>> =
        RefCell::new(BoundedLru::new(IMAGE_FAVICONS_KEPT));
}

pub fn favicon_of_image(image: &gpui::Image) -> Option<Favicon> {
    let id = image.id();
    if let Some(known) = IMAGE_FAVICONS.with(|kept| kept.borrow_mut().get(&id).cloned()) {
        return known;
    }
    let favicon = crate::primitives::web_image::thumbnail(&image.bytes, IMAGE_FAVICON_SIDE)
        .map(|raster| Favicon::Image(favicon_from_rgba(raster)));
    IMAGE_FAVICONS.with(|kept| kept.borrow_mut().insert(id, favicon.clone()));
    favicon
}
