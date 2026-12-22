use super::*;

impl Tx<'_> {
    pub(in crate::actions) fn forget_tabs(&mut self, ids: &[TabId]) {
        self.out.changes.forgotten_tabs.extend_from_slice(ids);
        self.close_tabs_recording(ids, false, false);
    }

    pub(in crate::actions) fn close_tabs_closed_elsewhere(&mut self, ids: &[TabId]) {
        let regular: Vec<TabId> = ids
            .iter()
            .filter(|id| self.s.tabs.contains_key(*id) && !self.s.in_pinned_container(id.as_str()))
            .cloned()
            .collect();
        if regular.is_empty() {
            return;
        }
        self.close_tabs_with_mode(&regular, false, RecordClosed::Elsewhere, &HashSet::new());
    }

    pub(in crate::actions) fn close_synced_tabs(&mut self, ids: &[TabId]) {
        let batch = (ids.len() > 1).then(|| self.ids.next("batch"));
        let mut rows = WindowRows::default();
        let entries: Vec<ClosedTab> = ids
            .iter()
            .filter_map(|id| self.s.tabs.get(id))
            .filter(|tab| !crate::tabs::is_blank_address(&tab.url))
            .filter(|tab| !crate::tabs::is_new_tab_url(&tab.url))
            .map(|tab| {
                let (index, profile_index) = rows.of(self.s, tab);
                ClosedTab {
                    group: None,
                    parents: Vec::new(),
                    ..self.closed_entry_at(tab, batch.as_deref(), false, index, profile_index)
                }
            })
            .collect();
        self.close_tabs_recording(ids, false, false);
        if !entries.is_empty() {
            self.closed_mut().push_closed_elsewhere(entries);
        }
    }
}
