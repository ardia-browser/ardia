use super::*;
use crate::profiles::Container;

fn container_name(name: &str) -> Result<String, ActionError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ActionError::Invalid("a container needs a name"));
    }
    Ok(name.to_owned())
}

fn container_icon(icon: Option<String>) -> Option<String> {
    icon.map(|icon| icon.trim().to_owned())
        .filter(|icon| !icon.is_empty())
}

impl BrowserState {
    fn check_container(
        &self,
        profile: &ProfileId,
        container: Option<&ContainerId>,
    ) -> Result<(), ActionError> {
        let owner = self
            .profiles
            .get(profile)
            .ok_or_else(|| ActionError::NoProfile(profile.to_string()))?;
        if let Some(id) = container
            && owner.container(id).is_none()
        {
            return Err(ActionError::NoContainer(id.to_string()));
        }
        Ok(())
    }

    pub fn container_members(
        &self,
        profile: &ProfileId,
        id: &ContainerId,
    ) -> Result<Vec<ProfileId>, ActionError> {
        self.check_container(profile, Some(id))?;
        let mut members = crate::profile_circles::shared_with(self, profile);
        members.retain(|p| self.profiles[p].container(id).is_some());
        Ok(members)
    }
}

impl Tx<'_> {
    pub(super) fn join_container_lists(&mut self) {
        for group in crate::profile_circles::data_groups(self.s) {
            let owner = group.data_id;
            let mut group = group.profile_ids;
            if group.len() < 2 {
                continue;
            }
            group.sort_by_key(|id| id.as_str() != owner);
            let mut merged = crate::profiles::merge_containers(
                group.iter().flat_map(|id| &self.s.profiles[id].containers),
            );
            for id in &group[1..] {
                for preset in crate::profiles::default_containers(id) {
                    if merged
                        .iter()
                        .any(|c| c.id != preset.id && c.name == preset.name)
                        && let Some(c) = merged.iter_mut().find(|c| **c == preset)
                    {
                        c.name = format!("{} ({})", c.name, self.s.profiles[id].name);
                    }
                }
            }
            for member in group {
                if self.s.profiles[&member].containers != merged {
                    self.profile_mut(&member)
                        .unwrap()
                        .containers
                        .clone_from(&merged);
                }
            }
        }
    }

    pub(super) fn assign_containers(
        &mut self,
        container: Option<ContainerId>,
        matches: impl Fn(&Tab) -> bool,
    ) {
        let changed: Vec<_> = self
            .s
            .tabs
            .values()
            .filter(|t| t.container_id != container && matches(t))
            .map(|t| t.id.clone())
            .collect();
        for id in changed {
            self.set_tab_container(&id, container.clone());
        }
    }

    fn set_tab_container(&mut self, id: &TabId, container: Option<ContainerId>) {
        if let Some(tab) = self.tab_mut(id) {
            tab.container_id = container;
            tab.live.new_tab_home = None;
        }
    }

    pub(super) fn owned_container(
        &self,
        profile: &ProfileId,
        container: Option<ContainerId>,
    ) -> Option<ContainerId> {
        container.filter(|id| self.s.check_container(profile, Some(id)).is_ok())
    }

    pub(super) fn settle_containers(&mut self, prev: &BrowserState) {
        if Arc::ptr_eq(&self.s.tabs, &prev.tabs) {
            return;
        }
        for id in crate::state::changed_tab_ids(&self.s.tabs, &prev.tabs) {
            if let Some(tab) = self.s.tabs.get(&id)
                && let Some(container) = &tab.container_id
                && self
                    .s
                    .check_container(&tab.profile_id, Some(container))
                    .is_err()
            {
                self.set_tab_container(&id, None);
            }
        }
    }

    pub(super) fn save_container(
        &mut self,
        profile: &ProfileId,
        existing: Option<ContainerId>,
        name: &str,
        color: ColorChoice,
        icon: Option<String>,
    ) -> Result<(), ActionError> {
        let name = container_name(name)?;
        let members = match &existing {
            Some(id) => self.s.container_members(profile, id)?,
            None if self.s.settings.spaces_enabled => {
                crate::profile_circles::shared_with(self.s, profile)
            }
            None => vec![profile.clone()],
        };
        let value = Container {
            id: existing.unwrap_or_else(|| self.ids.container()),
            name,
            color,
            icon: container_icon(icon),
        };
        for member in members {
            let list = &mut self.profile_mut(&member)?.containers;
            if let Some(old) = list.iter_mut().find(|c| c.id == value.id) {
                old.clone_from(&value);
            } else {
                list.push(value.clone());
            }
        }
        Ok(())
    }

    pub(super) fn delete_container(
        &mut self,
        profile: &ProfileId,
        container: &ContainerId,
    ) -> Result<(), ActionError> {
        let affected = self.s.container_members(profile, container)?;
        let note = self
            .s
            .container_to_delete(profile, container)
            .ok_or_else(|| ActionError::NoContainer(container.to_string()))?;
        for member in &affected {
            self.profile_mut(member)?
                .containers
                .retain(|c| c.id != *container);
        }
        self.s.note_deletion(note);
        self.assign_containers(None, |t| {
            affected.contains(&t.profile_id) && t.container_id.as_ref() == Some(container)
        });
        let left_in = |snapshot: &TabSnapshot| {
            affected.contains(&snapshot.profile_id)
                && snapshot.container_id.as_ref() == Some(container)
        };
        if self.s.closed.snapshots().any(left_in) {
            for snapshot in self.closed_mut().snapshots_mut() {
                if left_in(snapshot) {
                    snapshot.container_id = None;
                }
            }
        }
        let parked = |park: &crate::closed::ParkedPins| {
            park.tabs.iter().any(|parked| left_in(&parked.snapshot))
        };
        if self.s.persisted.parked_pins.values().any(parked) {
            let persisted = Arc::make_mut(&mut self.s.persisted);
            for parked in persisted
                .parked_pins
                .values_mut()
                .flat_map(|park| &mut park.tabs)
            {
                if left_in(&parked.snapshot) {
                    parked.snapshot.container_id = None;
                }
            }
            self.out.changes.note(Topics::PINS, false);
        }
        Ok(())
    }

    pub(super) fn open_in_container(
        &mut self,
        profile: &ProfileId,
        container: Option<ContainerId>,
        window: Option<WindowId>,
        url: Option<String>,
        new_window: bool,
    ) -> Result<(), ActionError> {
        self.s.check_container(profile, container.as_ref())?;
        let asked = window.filter(|id| {
            self.s
                .window(id.as_str())
                .is_some_and(|w| w.kind == WindowKind::Main)
        });
        let existing = asked
            .or_else(|| self.s.main_window_for(Some(profile)).cloned())
            .filter(|_| !new_window);
        let window = match existing {
            Some(window) => window,
            None => {
                let (window, _) =
                    self.open_bare_window(WindowKind::Main, Some(profile.clone()), None, true);
                self.out.window = Some(window.clone());
                window
            }
        };
        let opened = if url.is_none() {
            NewTab::by_command()
        } else {
            NewTab::default()
        };
        let tab = self.new_tab(
            &window,
            NewTab {
                url,
                profile: Some(profile.clone()),
                container,
                ..opened
            },
        )?;
        if new_window {
            self.activate(&tab);
        }
        Ok(())
    }

    pub(super) fn move_tab_to_container(
        &mut self,
        tab: &TabId,
        container: Option<ContainerId>,
    ) -> Result<(), ActionError> {
        let current = self.require_tab(tab)?;
        self.s
            .check_container(&current.profile_id, container.as_ref())?;
        self.assign_containers(container, |t| {
            t.profile_id == current.profile_id && t.pin_key() == current.pin_key()
        });
        Ok(())
    }
}
