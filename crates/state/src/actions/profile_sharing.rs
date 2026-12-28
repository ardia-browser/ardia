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
