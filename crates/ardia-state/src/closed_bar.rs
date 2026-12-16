use crate::closed::ClosedGroup;

impl crate::state::BrowserState {
    pub fn closed_groups_on_bar(&self, w: &crate::windows::BrowserWindow) -> Vec<&ClosedGroup> {
        if w.kind != crate::windows::WindowKind::Main
            || !self.settings.show_bookmarks
            || !self.settings.show_closed_groups_in_bookmarks_bar
        {
            return Vec::new();
        }
        let mut groups: Vec<_> = self
            .closed
            .groups
            .iter()
            .filter(|group| {
                group.tabs.first().is_some_and(|tab| tab.profile_id == w.profile_id)
            })
            .collect();
        groups.sort_by_key(|group| std::cmp::Reverse(group.closed_at));
        groups
    }
}
