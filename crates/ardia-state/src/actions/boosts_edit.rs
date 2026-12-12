use super::*;
use crate::boosts::{Boost, BoostPatch};

pub const BOOST_CREATED: &str = "boost_created";
pub const BOOST_IMPORTED: &str = "boost_imported";
pub const BOOST_EDITED: &str = "boost_edited";
pub const BOOST_DELETED: &str = "boost_deleted";
pub const BOOST_ZAP_USED: &str = "boost_zap_used";

impl Tx<'_> {
    fn edit_boosts(
        &mut self,
        profile: &ProfileId,
        change: impl FnOnce(&[Boost]) -> Option<Vec<Boost>>,
    ) -> bool {
        if profile.is_incognito() {
            return false;
        }
        let key = self.s.boosts_key(profile);
        let Some(next) = change(self.s.boosts.of(&key)) else {
            return false;
        };
        let changed = Arc::make_mut(&mut self.s.boosts).set(&key, next);
        if changed {
            self.out.changes.note(Topics::BOOSTS, false);
        }
        changed
    }

    fn add_boost_counted(&mut self, profile: &ProfileId, mut boost: Boost, count: &'static str) {
        boost.modified = self.now as f64;
        let added = self.edit_boosts(profile, |boosts| {
            let mut next = boosts.to_vec();
            next.push(boost);
            Some(next)
        });
        if added {
            self.out.counts.push((count, 1));
        }
    }

    pub(super) fn add_boost(
        &mut self,
        profile: &ProfileId,
        boost: Boost,
    ) -> Result<(), ActionError> {
        self.add_boost_counted(profile, boost, BOOST_CREATED);
        Ok(())
    }

    pub(super) fn import_boost(
        &mut self,
        profile: &ProfileId,
        boost: Boost,
    ) -> Result<(), ActionError> {
        self.add_boost_counted(profile, boost, BOOST_IMPORTED);
        Ok(())
    }

    pub(super) fn update_boost(
        &mut self,
        profile: &ProfileId,
        id: &str,
        patch: &BoostPatch,
    ) -> Result<(), ActionError> {
        let now = self.now as f64;
        let mut zaps_added = false;
        let changed = self.edit_boosts(profile, |boosts| {
            let at = boosts.iter().position(|boost| boost.id == id)?;
            zaps_added = patch.adds_zaps(&boosts[at]);
            let mut next = boosts.to_vec();
            next[at] = patch.applied(&boosts[at], now);
            Some(next)
        });
        if changed {
            self.out.counts.push((BOOST_EDITED, 1));
            if zaps_added {
                self.out.counts.push((BOOST_ZAP_USED, 1));
            }
        }
        Ok(())
    }

    pub(super) fn delete_boost(
        &mut self,
        profile: &ProfileId,
        id: &str,
    ) -> Result<(), ActionError> {
        let deleted = self.edit_boosts(profile, |boosts| {
            boosts.iter().any(|boost| boost.id == id).then(|| {
                boosts
                    .iter()
                    .filter(|boost| boost.id != id)
                    .cloned()
                    .collect()
            })
        });
        if deleted {
            self.out.counts.push((BOOST_DELETED, 1));
        }
        Ok(())
    }

    pub(super) fn replace_boosts(
        &mut self,
        profile: &ProfileId,
        boosts: Vec<Boost>,
    ) -> Result<(), ActionError> {
        self.edit_boosts(profile, |_| Some(boosts));
        Ok(())
    }
}
