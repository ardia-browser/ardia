use super::*;
use crate::profile_circles::{Destination, data_of, sharing_profiles};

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
            map.retain(|id, _| owners.contains(id.as_str()));
            if map.len() != old {
                self.out.changes.note(Topics::SETTINGS, false);
            }
        }
    }

    pub(super) fn prepare_spaces(&mut self, at_launch: bool) {
        if self.s.settings.spaces_enabled {
            if let Some(config) = self.s.paused_spaces.take() {
                config.restore(self.s, at_launch);
                self.out.changes.note(Topics::PROFILES, false);
            }
            self.join_container_lists();
            self.prune_profile_config();
        }
    }

    pub(super) fn move_space(
        &mut self,
        id: &ProfileId,
        target: Destination,
    ) -> Result<(), ActionError> {
        if !self.s.settings.spaces_enabled || !self.s.profiles.contains_key(id) {
            return Err(ActionError::Invalid("Space is unavailable"));
        }
        let with = match target {
            Destination::Existing(with) => with,
            Destination::New(name) => {
                let new = self.create_profile("New Space", None, None, None)?;
                self.out.changes.note(Topics::SETTINGS, false);
                Arc::make_mut(&mut self.s.settings)
                    .local_profile_names
                    .insert(new.to_string(), name);
                new
            }
        };
        if !self.s.profiles.contains_key(&with) {
            return Err(ActionError::NoProfile(with.to_string()));
        }
        if data_of(self.s, id) == data_of(self.s, &with) {
            return Ok(());
        }
        if sharing_profiles(self.s, id).is_empty() {
            let blank = self.create_profile("New Space", None, None, None)?;
            self.share_profile_data(&blank, id)?;
        }
        self.share_profile_data(id, &with)
    }

    pub(super) fn share_profile_data(
        &mut self,
        id: &ProfileId,
        with: &ProfileId,
    ) -> Result<(), ActionError> {
        let data_id =
            data_of(self.s, with).ok_or_else(|| ActionError::NoProfile(with.to_string()))?;
        if data_of(self.s, id).as_ref() == Some(&data_id) {
            return Ok(());
        }
        let containers = self
            .s
            .settings
            .spaces_enabled
            .then(|| self.s.profiles[with].containers.clone());
        let profile = self.profile_mut(id)?;
        profile.data_id = (data_id != id.as_str()).then_some(data_id);
        if let Some(containers) = containers {
            profile.containers = containers;
            self.assign_containers(None, |t| &t.profile_id == id);
        }
        self.prune_profile_config();
        Ok(())
    }
}
