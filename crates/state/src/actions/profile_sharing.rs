use super::*;
use crate::profile_circles::{Destination, sharing_profiles};

impl Tx<'_> {
    pub(super) fn prune_profile_config(&mut self) {
        if !self.s.settings.spaces_enabled {
            return;
        }
        let owners: HashSet<_> = self.s.profiles.values().map(|p| p.data_key()).collect();
        let settings = Arc::make_mut(&mut self.s.settings);
        for map in [
            &mut settings.local_profile_names,
            &mut settings.local_profile_icons,
        ] {
            let old = map.len();
            map.retain(|id, _| {
                owners.contains(id.as_str())
                    || self.s.persisted.unassigned_profiles.contains_key(id)
            });
            if map.len() != old {
                self.out.changes.note(Topics::SETTINGS, false);
            }
        }
    }

    pub(super) fn prepare_spaces(&mut self) {
        if self.s.settings.spaces_enabled {
            self.join_container_lists();
            self.prune_profile_config();
            let groups = crate::profile_circles::data_groups(self.s);
            let names = &mut Arc::make_mut(&mut self.s.settings).local_profile_names;
            for (index, group) in groups.into_iter().enumerate() {
                names
                    .entry(group.data_id)
                    .or_insert_with(|| format!("Unnamed Profile {}", index + 1));
            }
        } else if !self.s.persisted.unassigned_profiles.is_empty() {
            let unused =
                std::mem::take(&mut Arc::make_mut(&mut self.s.persisted).unassigned_profiles);
            for (owner, containers) in unused {
                let key = ProfileId::new(&owner);
                let id = if self.s.profiles.contains_key(&key) {
                    self.ids.profile()
                } else {
                    key
                };
                let name = crate::profile_circles::local_name(self.s, &owner);
                let mut profile = Profile::new(id.clone(), &name, ProfileColor::Plum, self.now);
                profile.data_id = (id.as_str() != owner).then(|| owner.clone());
                profile.containers = containers;
                profile.icon = self.s.settings.local_profile_icons.get(&owner).cloned();
                Arc::make_mut(&mut self.s.profiles).insert(id.clone(), Arc::new(profile));
                Arc::make_mut(&mut self.s.profile_order).push(id.clone());
                push_unique(&mut self.out.changes.profiles, &id);
            }
            self.out.changes.note(Topics::PROFILES, false);
        }
    }

    pub(super) fn keep_profile(&mut self, id: &ProfileId) {
        if sharing_profiles(self.s, id).is_empty() {
            let p = &self.s.profiles[id];
            Arc::make_mut(&mut self.s.persisted)
                .unassigned_profiles
                .insert(p.data_key().into(), p.containers.clone());
        }
    }

    pub(super) fn create_data_profile(&mut self, name: String) -> Result<ProfileId, ActionError> {
        if !self.s.settings.spaces_enabled || name.trim().is_empty() {
            return Err(ActionError::Invalid(
                "Profile needs a name and Spaces enabled",
            ));
        }
        let tag = crate::sync_engine::sync_core::new_file_id()
            .map_err(|_| ActionError::Invalid("Could not create profile ID"))?;
        let id = ProfileId::new(format!("dp-{tag}"));
        Arc::make_mut(&mut self.s.persisted)
            .unassigned_profiles
            .insert(id.to_string(), crate::profiles::default_containers(&id));
        Arc::make_mut(&mut self.s.settings)
            .local_profile_names
            .insert(id.to_string(), name);
        self.out
            .changes
            .note(Topics::SETTINGS | Topics::PROFILES, false);
        Ok(id)
    }

    pub(super) fn move_space(
        &mut self,
        id: &ProfileId,
        target: Destination,
    ) -> Result<(), ActionError> {
        if !target.available(self.s, id) {
            return Err(ActionError::Invalid("Space is unavailable"));
        }
        let owner = match target {
            Destination::Existing(key) => key,
            Destination::Synced(key) => {
                if !crate::profile_circles::has_profile(self.s, key.as_str()) {
                    Arc::make_mut(&mut self.s.persisted)
                        .unassigned_profiles
                        .insert(key.to_string(), crate::profiles::default_containers(&key));
                }
                key
            }
            Destination::New(name) => self.create_data_profile(name)?,
        };
        if self.s.profiles[id].data_key() == owner.as_str() {
            return Ok(());
        }
        self.keep_profile(id);
        self.bind_profile(id, owner.as_str())
    }
}
