use super::*;
use crate::settings::NewTabPosition;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewTabSource {
    #[default]
    Elsewhere,
    NewTabCommand,
}

impl NewTab {
    pub fn by_command() -> Self {
        NewTab {
            source: NewTabSource::NewTabCommand,
            ..NewTab::default()
        }
    }
}

impl Tx<'_> {
    pub(super) fn join_current_group(&mut self, id: &TabId, current: Option<&TabId>) {
        let Some(tab) = self.s.tabs.get(id).filter(|t| t.pin.is_none()) else {
            return;
        };
        let position = crate::strip_mode::new_tab_position_in(self.s, tab.window_id.as_str());
        if position != NewTabPosition::NextToCurrent {
            return;
        }
        let group = current
            .filter(|current| !self.s.in_pinned_container(current.as_str()))
            .and_then(|current| self.s.group_of(current.as_str()))
            .filter(|g| g.window_id == tab.window_id && g.profile_id == tab.profile_id)
            .map(|g| g.id.clone());
        if let Some(group) = group {
            self.join_group(&group, id);
        }
    }
}
