use super::*;

pub fn is_page_unloaded(s: &BrowserState, id: &TabId) -> bool {
    let Some(t) = s.tabs.get(id) else {
        return false;
    };
    let needs_page = !t.url.is_empty() && !has_page(t) && !is_frozen(t);
    if !needs_page {
        return false;
    }
    let live = live_pin_keys(&s.tabs).contains(t.pin_key());
    !live || holder_of(s, id).is_none()
}

pub fn is_page_asleep(s: &BrowserState, tab: &Tab) -> bool {
    tab.page.is_asleep()
        && (!live_pin_keys(&s.tabs).contains(tab.pin_key()) || holder_of(s, &tab.id).is_none())
}

pub fn is_unloaded_pin(s: &BrowserState, id: &TabId) -> bool {
    is_page_unloaded(s, id) && s.in_pinned_container(id.as_str())
}
