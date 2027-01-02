use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Dirty(u8);

impl Dirty {
    pub(super) const SESSION: Dirty = Dirty(1);
    pub(super) const DOWNLOADS: Dirty = Dirty(1 << 1);
    pub(super) const BOOKMARKS: Dirty = Dirty(1 << 2);
    pub(super) const AIR_TRAFFIC: Dirty = Dirty(1 << 3);
    pub(super) const TYPED_REDIRECTS: Dirty = Dirty(1 << 4);
    pub(super) const BOOSTS: Dirty = Dirty(1 << 5);

    pub(super) fn of(changes: &ChangeSet) -> Dirty {
        let mut bits = 0u8;
        if changes.persists_session() {
            bits |= Self::SESSION.0;
        }
        if changes.persists_downloads() {
            bits |= Self::DOWNLOADS.0;
        }
        if changes.topics.intersects(Topics::BOOKMARKS) {
            bits |= Self::BOOKMARKS.0;
        }
        if changes.topics.intersects(Topics::AIR_TRAFFIC) {
            bits |= Self::AIR_TRAFFIC.0;
        }
        if changes.topics.intersects(Topics::TYPED_REDIRECTS) {
            bits |= Self::TYPED_REDIRECTS.0;
        }
        if changes.topics.intersects(Topics::BOOSTS) {
            bits |= Self::BOOSTS.0;
        }
        Dirty(bits)
    }

    pub(super) fn replacing(current: &BrowserState, next: &BrowserState) -> Dirty {
        let mut dirty = Self::SESSION;
        for (same, flag) in [
            (
                Arc::ptr_eq(&current.downloads, &next.downloads),
                Self::DOWNLOADS,
            ),
            (
                Arc::ptr_eq(&current.bookmarks, &next.bookmarks),
                Self::BOOKMARKS,
            ),
            (
                Arc::ptr_eq(&current.air_traffic, &next.air_traffic),
                Self::AIR_TRAFFIC,
            ),
            (
                Arc::ptr_eq(&current.typed_redirects, &next.typed_redirects),
                Self::TYPED_REDIRECTS,
            ),
            (Arc::ptr_eq(&current.boosts, &next.boosts), Self::BOOSTS),
        ] {
            if !same {
                dirty.set(flag);
            }
        }
        dirty
    }

    pub(super) const fn has(self, flag: Dirty) -> bool {
        self.0 & flag.0 != 0
    }

    pub(super) fn set(&mut self, flag: Dirty) {
        self.0 |= flag.0;
    }

    pub(super) const fn any(self) -> bool {
        self.0 != 0
    }

    pub(super) const fn union(self, other: Dirty) -> Dirty {
        Dirty(self.0 | other.0)
    }
}
