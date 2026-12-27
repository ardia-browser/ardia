use super::*;
use crate::actions::pin_homes::same_address;

impl Tx<'_> {
    pub(super) fn restore_origin_or_keep_open(
        &mut self,
        window: &WindowId,
        tab_id: &TabId,
        origin: &PaneOrigin,
    ) {
        let Some(pane) = self.s.tabs.get(tab_id).cloned() else {
            return;
        };
        let pins = if self.leads_to_pins(&pane, origin) {
            self.pins_made_again(&pane, origin)
        } else {
            Vec::new()
        };
        let shows_the_page = |pin: &Arc<Tab>| {
            same_address(&pin.url, &pane.url) && pin.container_id == pane.container_id
        };
        match pins.iter().find(|pin| pin.window_id == pane.window_id) {
            Some(_) if !pins.iter().all(shows_the_page) => self.keep_as_regular_tab(&pane),
            Some(pin) => self.go_back_into(&pane, pin),
            None => self.restore_single_origin(window, tab_id, origin),
        }
    }

    fn leave_groups_of(&mut self, pane: &Tab) {
        let left = groups::leave_groups(&self.s.groups, &HashSet::from([pane.id.clone()]));
        if left != *self.s.groups {
            self.set_groups(left);
        }
    }

    fn keep_as_regular_tab(&mut self, pane: &Tab) {
        if groups::in_pinned_group(&self.s.groups, pane.id.as_str()) {
            self.leave_groups_of(pane);
        }
        if let Some(t) = self.tab_mut(&pane.id) {
            t.pin = None;
            t.pinned_url = None;
            t.pinned_favicon = None;
        }
    }

    fn go_back_into(&mut self, pane: &Tab, pin: &Tab) {
        self.leave_groups_of(pane);
        self.join_lane(&pin.id, std::slice::from_ref(&pane.id));
        if let Some(t) = self.tab_mut(&pane.id) {
            t.pin = pin.pin.clone();
            t.pin_key = pin_mirror::key_field(pane.id.as_str(), pin.pin_key());
            t.pinned_url = pin.pinned_url.clone();
            t.pinned_favicon = pin.pinned_favicon.clone();
            t.custom_title = pin.custom_title.clone();
            t.custom_icon = pin.custom_icon.clone();
            t.tile_letters = pin.tile_letters.clone();
            t.reopen_at_pinned_url = pin.reopen_at_pinned_url;
        }
        let pin_is_shown = self
            .s
            .windows
            .get(&pin.window_id)
            .is_some_and(|w| pin_mirror::dropped_copies::outlives_its_pin(w, pin));
        let behind = pane.page.is_asleep() || pin_is_shown;
        if let Some(w) = self.window_mut(&pane.window_id) {
            w.tab_ids.retain(|t| *t != pane.id);
            let pin_at = w.tab_ids.iter().position(|t| *t == pin.id);
            let at = pin_at.map_or(0, |i| i + usize::from(behind));
            w.tab_ids.insert(at, pane.id.clone());
        }
    }

    fn leads_to_pins(&self, pane: &Tab, origin: &PaneOrigin) -> bool {
        let mut inner_first = origin.groups.iter().rev();
        let still_there = inner_first.find_map(|g| {
            let group = self.s.groups.get(&g.id)?;
            let beside = group.window_id == pane.window_id && group.profile_id == pane.profile_id;
            beside.then_some(group.pinned)
        });
        let outer = origin.groups.first().map(|g| g.pinned);
        still_there.or(outer).unwrap_or(origin.pin.is_some())
    }

    fn pins_made_again(&self, pane: &Tab, origin: &PaneOrigin) -> Vec<Arc<Tab>> {
        let key = origin.pin_key.as_deref().unwrap_or(pane.id.as_str());
        let pins = self.s.tabs.values().filter(|t| {
            t.id != pane.id
                && t.pin_key() == key
                && t.profile_id == pane.profile_id
                && self.s.in_pinned_container(t.id.as_str())
        });
        pins.cloned().collect()
    }
}
