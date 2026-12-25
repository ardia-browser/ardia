use super::*;

impl Tx<'_> {
    pub(super) fn mark_placeholder(&mut self, tab: &TabId, split: Option<&SplitId>) {
        if let Some(t) = self.tab_mut(tab) {
            t.live.placeholder_in = split.filter(|_| t.shows_new_tab()).cloned();
        }
    }

    pub(super) fn placeholder_copies(&self, pane: &TabId) -> Vec<TabId> {
        let Some(pane) = self.s.tabs.get(pane) else {
            return Vec::new();
        };
        let same_profile = self
            .s
            .tabs
            .values()
            .filter(|t| t.profile_id == pane.profile_id);
        let copies: Vec<&Arc<Tab>> = same_profile
            .filter(|t| t.pin_key() == pane.pin_key())
            .collect();
        let marked = copies.iter().any(|t| {
            let split = self.s.split_of(t.id.as_str()).map(|v| &v.id);
            split.is_some() && split == t.live.placeholder_in.as_ref()
        });
        if !marked || !copies.iter().all(|t| never_had_a_page(t)) {
            return Vec::new();
        }
        copies.iter().map(|t| t.id.clone()).collect()
    }

    pub(super) fn drop_into_pane(&mut self, pane: &TabId, tab: &TabId) -> Result<(), ActionError> {
        let copies = self.placeholder_copies(pane);
        self.put_tab_in_pane(pane, tab)?;
        self.close_tabs_recording(&copies, false, false);
        Ok(())
    }
}

fn never_had_a_page(t: &Tab) -> bool {
    let untouched = t.live.navigation.is_none() && t.page.wake.is_none();
    let blank = t.shows_new_tab() && !t.page.has_page() && t.pin_home().is_empty();
    blank && untouched && t.custom_title.is_none()
}
