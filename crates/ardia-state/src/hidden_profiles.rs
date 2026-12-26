use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::actions::{ActionError, ProfilePatch};
use crate::ids::ProfileId;
use crate::json;
use crate::shortcuts::{Platform, ShortcutSource, default_sources_hiding};
use crate::state::BrowserState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileVisibility {
    #[default]
    Shown,
    Hidden,
}

impl ProfileVisibility {
    pub fn is_shown(&self) -> bool {
        *self == Self::Shown
    }

    pub fn is_hidden(&self) -> bool {
        *self == Self::Hidden
    }
}

impl From<bool> for ProfileVisibility {
    fn from(hidden: bool) -> Self {
        if hidden { Self::Hidden } else { Self::Shown }
    }
}

impl Serialize for ProfileVisibility {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(self.is_hidden())
    }
}

impl<'de> Deserialize<'de> for ProfileVisibility {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        json::true_flag(deserializer).map(Self::from)
    }
}

pub fn around_hidden(everyone: &[ProfileId], shown: Vec<ProfileId>) -> Vec<ProfileId> {
    let mut next = shown.iter();
    everyone
        .iter()
        .filter_map(|id| {
            if shown.contains(id) {
                next.next()
            } else {
                Some(id)
            }
        })
        .cloned()
        .collect()
}

impl BrowserState {
    pub fn profile_hidden(&self, id: &ProfileId) -> bool {
        self.profiles
            .get(id)
            .is_some_and(|p| p.visibility.is_hidden())
    }

    pub fn can_hide_profile(&self, id: &ProfileId) -> bool {
        self.profile_order.iter().any(|other| {
            other != id
                && self
                    .profiles
                    .get(other)
                    .is_some_and(|p| !p.visibility.is_hidden())
        })
    }

    pub fn switcher_order(&self, current: &ProfileId) -> Arc<Vec<ProfileId>> {
        if !self.profiles.values().any(|p| p.visibility.is_hidden()) {
            return Arc::clone(&self.profile_order);
        }
        Arc::new(
            self.profile_order
                .iter()
                .filter(|id| *id == current || !self.profile_hidden(id))
                .cloned()
                .collect(),
        )
    }

    pub fn shortcut_sources(&self, platform: Platform) -> Vec<ShortcutSource> {
        default_sources_hiding(platform, &self.profile_order, |id| self.profile_hidden(id))
    }

    pub(crate) fn refuse_hiding_the_last(
        &self,
        id: &ProfileId,
        patch: &ProfilePatch,
    ) -> Result<(), ActionError> {
        if patch.hidden == Some(true) && !self.can_hide_profile(id) {
            return Err(ActionError::Invalid(
                "the last shown profile can't be hidden",
            ));
        }
        Ok(())
    }

    pub(crate) fn keep_a_profile_shown(&mut self) {
        if self.profiles.values().any(|p| p.visibility.is_shown()) {
            return;
        }
        let first = self.profile_order[0].clone();
        if let Some(found) = Arc::make_mut(&mut self.profiles).get_mut(&first) {
            Arc::make_mut(found).visibility = ProfileVisibility::Shown;
        }
    }
}
