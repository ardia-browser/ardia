use super::*;
use crate::actions::pin_homes::same_address;

impl Tx<'_> {
    pub(super) fn stays_a_regular_tab(&mut self, pane: &Tab, origin: &PaneOrigin) -> bool {
        if !self.leads_to_pins(pane, origin) || !self.is_pinned_again(pane, origin) {
            return false;
        }
        if groups::in_pinned_group(&self.s.groups, pane.id.as_str()) {
            let left = groups::leave_groups(&self.s.groups, &HashSet::from([pane.id.clone()]));
            self.set_groups(left);
        }
        if let Some(t) = self.tab_mut(&pane.id) {
            t.pin = None;
            t.pinned_url = None;
            t.pinned_favicon = None;
            t.pin_key = None;
        }
        true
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

    fn is_pinned_again(&self, pane: &Tab, origin: &PaneOrigin) -> bool {
        let key = origin.pin_key.as_deref().unwrap_or(pane.id.as_str());
        let pins = self.s.tabs.values().filter(|t| {
            t.id != pane.id
                && t.pin_key() == key
                && t.profile_id == pane.profile_id
                && self.s.in_pinned_container(t.id.as_str())
        });
        let (mut in_window, mut on_another_page) = (false, false);
        for pin in pins {
            in_window |= pin.window_id == pane.window_id;
            on_another_page |= !same_address(&pin.url, &pane.url);
        }
        in_window && on_another_page
    }
}
