use super::*;

const KEPT_PAGE_CSS: usize = 32;

pub(super) fn register_page_css(roles: &ColorRoles) -> u64 {
    use std::hash::{Hash, Hasher};
    let css = ardia_theme::theme_file::plugin_page_css(roles);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    css.hash(&mut hasher);
    let key = hasher.finish();
    PAGE_CSS.with(|kept| {
        let mut kept = kept.borrow_mut();
        if !kept.contains_key(&key) {
            if kept.len() >= KEPT_PAGE_CSS {
                kept.clear();
            }
            kept.insert(key, Rc::from(css));
        }
    });
    key
}

pub fn page_css(key: u64) -> Option<Rc<str>> {
    PAGE_CSS.with(|kept| kept.borrow().get(&key).cloned())
}
