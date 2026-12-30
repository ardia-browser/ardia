use super::*;

impl SessionData {
    fn loads_profile(&self, profile: &ProfileId) -> bool {
        self.profiles.contains_key(profile)
            || (self.profiles.is_empty() && profile.as_str() == crate::ids::DEFAULT_PROFILE_ID)
    }

    pub(crate) fn holds_pages(&self) -> bool {
        self.tabs
            .values()
            .zip(listed_tabs(self))
            .any(|(tab, listed)| {
                self.loads_profile(&tab.profile_id)
                    && (listed || can_relist(tab))
                    && (tab.is_pinned() || !crate::tabs::is_new_tab_url(&tab.url))
            })
            || self
                .parked_pins
                .iter()
                .any(|(profile, pins)| self.loads_profile(profile) && !pins.tabs.is_empty())
    }
}

fn can_relist(tab: &Tab) -> bool {
    tab.is_pinned() || !crate::tabs::is_blank_address(&tab.url)
}

fn listed_tabs(data: &SessionData) -> Vec<bool> {
    let mut listed = vec![false; data.tabs.len()];
    for window in data.windows.values() {
        for id in &window.tab_ids {
            if let Some((at, _, tab)) = data.tabs.get_full(id)
                && tab.window_id == window.id
            {
                listed[at] = true;
            }
        }
    }
    listed
}

pub(super) fn relist(data: &mut SessionData, now: Millis) -> usize {
    let listed = listed_tabs(data);
    if listed.iter().all(|listed| *listed) {
        return 0;
    }
    let unlisted: Vec<(TabId, WindowId, ProfileId)> = data
        .tabs
        .values()
        .zip(listed)
        .filter_map(|(tab, listed)| (!listed).then_some(tab))
        .filter(|tab| can_relist(tab))
        .filter(|tab| data.loads_profile(&tab.profile_id))
        .map(|tab| {
            (
                tab.id.clone(),
                tab.window_id.clone(),
                tab.profile_id.clone(),
            )
        })
        .collect();
    let found = unlisted.len();
    for (tab, window, profile) in unlisted {
        data.windows
            .entry(window.clone())
            .or_insert_with(|| BrowserWindow::new(window, WindowKind::Main, profile, now))
            .tab_ids
            .push(tab);
    }
    found
}
