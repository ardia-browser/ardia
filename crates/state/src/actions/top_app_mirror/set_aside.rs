use super::*;

pub(super) fn before(
    prev: &BrowserState,
    authored: &BrowserState,
    member: &Member,
) -> Option<Section> {
    let profile = &member.profile;
    let mut showed = prev
        .windows
        .values()
        .filter(|w| w.kind == WindowKind::Main && profiles_of(prev, w).contains(profile))
        .peekable();
    if showed.peek().is_none() {
        let aside = prev.persisted.parked_pins.contains_key(profile);
        return aside.then(|| parked_section(prev, profile));
    }
    let aside = parked_section(authored, profile);
    let is_kept = |item: &Item| {
        let mut kept = aside.items.iter();
        kept.any(|k| k.tab.pin_key() == item.tab.pin_key())
    };
    let closed = showed.all(|w| {
        let had = top_app_items(&section_of(prev, w, profile));
        !authored.windows.contains_key(&w.id) && had.iter().all(is_kept)
    });
    (closed && member.window.is_none()).then_some(aside)
}

pub(super) fn moves_to_home(
    was: &ParkedTab,
    tab: &Tab,
    settings: &crate::settings::Settings,
) -> bool {
    let snapshot = &was.snapshot;
    let home = tab.pin_home();
    if snapshot.pinned_url.as_deref() == Some(home) || same_address(&snapshot.url, home) {
        return false;
    }
    let mut choosing = parked_tile_tab(was, &snapshot.profile_id);
    choosing.reopen_at_pinned_url = tab.reopen_at_pinned_url;
    !keeps_last_page(settings, &choosing)
}
