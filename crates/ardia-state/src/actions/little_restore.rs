use super::*;

impl Tx<'_> {
    pub(super) fn restore_into_little(
        &mut self,
        entry: &ClosedTab,
        wake: Option<String>,
    ) -> Result<TabId, ActionError> {
        let profile =
            Some(entry.tab.profile_id.clone()).filter(|p| self.s.profiles.contains_key(p));
        let initial_url = (!entry.tab.url.is_empty()).then(|| entry.tab.url.clone());
        let window = self.open_window(WindowKind::LittleArdia, profile, initial_url, None)?;
        let first = self.s.windows[&window]
            .tab_ids
            .first()
            .cloned()
            .ok_or(ActionError::Invalid("Little Ardia has no page"))?;
        let snapshot = entry.tab.clone();
        self.edit_window(&window, Topics::CHROME, |w| {
            w.chrome.command_bar.open &= !snapshot.empty.is_kept()
        })?;
        let container = self.owned_container(&snapshot.profile_id, snapshot.container_id.clone());
        if let Some(t) = self.tab_mut(&first) {
            t.container_id = container;
            t.set_url_keeping(snapshot.url, snapshot.empty);
            t.title = snapshot.title;
            t.favicon = snapshot.favicon;
            t.muted = snapshot.muted;
            t.zoom = snapshot.zoom;
            t.page = TabPage {
                kind: PageKind::Idle,
                wake,
                nav: None,
                nav_seq: 0,
                made_by: None,
            };
        }
        Ok(first)
    }
}
