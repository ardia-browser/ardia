use std::collections::HashMap;

use ardia_state::ProfileId;

use crate::import_readers::arc_extras::KnownSpace;

pub struct ArcHomes<'a> {
    pub spaces: &'a HashMap<String, ProfileId>,
    pub named: &'a dyn Fn(&str) -> Option<ProfileId>,
    pub fallback: ProfileId,
    pub wanted: &'a dyn Fn(&str) -> bool,
}

impl ArcHomes<'_> {
    pub(super) fn cleared(&self, space_id: Option<&str>, space_name: Option<&str>) -> bool {
        space_name.is_some()
            && space_id.is_some_and(|id| !(self.wanted)(id))
            && home_of(space_id, space_name, self).is_none()
    }

    pub(super) fn missed(&self, left_behind: &[KnownSpace]) -> usize {
        left_behind
            .iter()
            .filter(|space| {
                let (id, name) = space.as_ref().map(|(id, name)| (&**id, &**name)).unzip();
                !self.cleared(id, name)
            })
            .count()
    }
}

pub(super) fn home_of(
    space_id: Option<&str>,
    space_name: Option<&str>,
    homes: &ArcHomes<'_>,
) -> Option<ProfileId> {
    space_id
        .and_then(|id| homes.spaces.get(id).cloned())
        .or_else(|| space_name.and_then(|n| (homes.named)(n)))
}
