use super::*;

impl Tx<'_> {
    pub(super) fn expand_pins_on_pin(&mut self, prev: &BrowserState) {
        if Arc::ptr_eq(&self.s.tabs, &prev.tabs) && Arc::ptr_eq(&self.s.groups, &prev.groups) {
            return;
        }
        let folded: Vec<ProfileId> = self
            .s
            .profiles
            .iter()
            .filter(|(_, p)| p.pinned_collapsed == Some(true))
            .map(|(id, _)| id.clone())
            .collect();
        for profile in folded {
            if entered_pinned_section(self.s, prev, &profile) {
                let _ = self.update_profile(
                    &profile,
                    ProfilePatch {
                        pinned_collapsed: Some(false),
                        ..ProfilePatch::default()
                    },
                );
            }
        }
    }
}

fn pinned_row_in(tab: &Tab, profile: &ProfileId) -> bool {
    &tab.profile_id == profile && tab.pin.as_ref().is_some_and(TabPin::is_row)
}

fn in_pinned_group_of(s: &BrowserState, id: &TabId, profile: &ProfileId) -> bool {
    s.groups
        .values()
        .any(|g| g.pinned && &g.profile_id == profile && g.tab_ids.contains(id))
}

fn pinned_section_tabs(s: &BrowserState, profile: &ProfileId) -> HashSet<TabId> {
    let mut ids: HashSet<TabId> = s
        .groups
        .values()
        .filter(|g| g.pinned && &g.profile_id == profile)
        .flat_map(|g| g.tab_ids.iter().cloned())
        .collect();
    ids.extend(
        s.tabs
            .values()
            .filter(|t| pinned_row_in(t, profile))
            .map(|t| t.id.clone()),
    );
    ids
}

fn entered_pinned_section(s: &BrowserState, prev: &BrowserState, profile: &ProfileId) -> bool {
    if Arc::ptr_eq(&s.groups, &prev.groups) {
        return s.tabs.iter().any(|(id, tab)| {
            prev.tabs.get(id).is_some_and(|was| {
                !Arc::ptr_eq(was, tab)
                    && pinned_row_in(tab, profile)
                    && !pinned_row_in(was, profile)
                    && !in_pinned_group_of(s, id, profile)
            })
        });
    }
    let before = pinned_section_tabs(prev, profile);
    pinned_section_tabs(s, profile)
        .iter()
        .any(|id| prev.tabs.contains_key(id) && !before.contains(id))
}
