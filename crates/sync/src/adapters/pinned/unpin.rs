use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use state::actions::same_address;
use state::groups;
use state::pin_share::holder_of_page;
use state::sync_engine::scope::ApplyRecords;
use state::sync_engine::{IndexMap, IndexSet};
use state::tabs::Tab;
use state::windows::WindowKind;
use state::{BrowserState, GroupId, ProfileId, TabId};

use super::open_tabs::{
    OPEN_GROUP, OPEN_TAB, OpenGroupValue, OpenTabValue, open_group_value, open_tab_value,
    syncs_as_open_tab,
};
use super::tree::Tree;
use super::{PIN_GROUP, PIN_NEST_GROUP, new_group_id, new_tab_id, tab_mut};

pub(super) fn stays_open(s: &BrowserState, t: &Tab) -> bool {
    t.page.has_page()
        || s.windows
            .get(&t.window_id)
            .is_some_and(|w| w.active_tab_ids.values().any(|a| *a == t.id))
}

pub(super) fn keeps_matched_key(
    s: &BrowserState,
    t: &Tab,
    has_own_page: bool,
    mut pinned_homes: impl Iterator<Item = String>,
) -> bool {
    let is_picture = holder_of_page(Some(t)).is_some();
    let window = s.windows.get(&t.window_id);
    if is_picture && window.is_some_and(|w| w.profile_id != t.profile_id) {
        return false;
    }
    stays_open(s, t)
        || has_own_page
            && !is_picture
            && !pinned_homes.any(|home| same_address(&home, t.pin_home()))
}

pub(super) fn unpin_gone(
    s: &mut BrowserState,
    profile: &ProfileId,
    (keys, members): (&IndexSet<&str>, &HashSet<TabId>),
    keeps_key: impl Fn(&BrowserState, &Tab) -> bool,
    gone: &mut IndexSet<String>,
) {
    if keys.is_empty() {
        return;
    }
    let windows = s.windows.values().filter(|w| w.kind == WindowKind::Main);
    let listed = windows.flat_map(|w| w.tab_ids.iter());
    let open = listed.filter_map(|id| s.tabs.get(id)).filter(|t| {
        t.profile_id == *profile
            && keys.contains(t.pin_key())
            && (t.pin.is_some() || members.contains(&t.id))
            && keeps_key(s, t)
    });
    gone.extend(open.map(|t| t.id.to_string()));
    unpin_keeping_one_key(s, gone);
}

fn unpin_keeping_one_key(s: &mut BrowserState, gone: &IndexSet<String>) {
    let mut unpinned: Vec<Arc<Tab>> = gone
        .iter()
        .filter_map(|id| s.tabs.get(id.as_str()).cloned())
        .collect();
    unpinned.sort_by_key(|t| !t.page.has_page());
    let shared = s.settings.share_tabs_across_windows;
    let mut keyed = HashSet::new();
    for was in unpinned {
        let first = keyed.insert(was.pin_key().to_owned());
        if let Some(tab) = tab_mut(s, was.id.as_str()) {
            tab.pin = None;
            tab.pinned_url = None;
            tab.pinned_favicon = None;
            if !first && !shared {
                tab.pin_key = Some(new_tab_id().to_string());
            }
        }
    }
}

#[derive(Default)]
pub(super) struct RegularFolders {
    kept: HashSet<GroupId>,
    moved: IndexMap<String, OpenTabValue>,
    groups: IndexMap<String, OpenGroupValue>,
}

impl RegularFolders {
    pub(super) fn leave_pinned_folders(&self, s: &mut BrowserState, gone: &IndexSet<String>) {
        if !gone.is_empty() {
            let gone = gone.iter().map(TabId::new).collect();
            s.groups = Arc::new(groups::leave_groups_keeping(&s.groups, &gone, &self.kept));
        }
    }

    pub(super) fn place_moved_tabs(&self, s: &mut BrowserState, profile: &ProfileId, now: i64) {
        if !self.moved.is_empty() {
            super::open_tabs::arrange(s, profile, &self.moved, &self.groups, now);
        }
    }
}

pub(super) fn regular_folders(
    s: &mut BrowserState,
    profile: &ProfileId,
    changed: &IndexSet<String>,
    listed: impl Fn(&str) -> bool,
    records: &ApplyRecords,
    gone: &IndexSet<String>,
) -> RegularFolders {
    let removed: HashSet<_> = changed
        .iter()
        .filter_map(|k| {
            let key = k
                .strip_prefix(PIN_GROUP)
                .or_else(|| k.strip_prefix(PIN_NEST_GROUP))?;
            let regular = records.record(&format!("{OPEN_GROUP}{key}"))?;
            (!listed(key) && regular.v.is_object()).then_some(key)
        })
        .collect();
    if removed.is_empty() {
        return RegularFolders::default();
    }
    let groups: IndexMap<_, _> = records
        .state()
        .records
        .iter()
        .filter_map(|(k, r)| {
            let key = k.strip_prefix(OPEN_GROUP)?;
            Some((key.to_owned(), open_group_value(Some(&r.v))?))
        })
        .collect();
    let parents = groups.iter().map(|(key, g)| {
        let parent = g.p.as_deref().filter(|p| groups.contains_key(*p));
        (key.as_str(), parent)
    });
    let tree = Tree::of(&parents.collect(), |key| key);
    let mut moved = IndexMap::new();
    let folders: Vec<_> = s
        .groups
        .values()
        .filter(|g| g.pinned && g.profile_id == *profile && removed.contains(g.pin_key()))
        .cloned()
        .collect();
    let shared = s.settings.share_tabs_across_windows;
    let mut kept = HashMap::new();
    for folder in folders {
        let key = folder.pin_key();
        let ids = folder.tab_ids.iter().cloned();
        let (open, mirrored): (Vec<TabId>, Vec<TabId>) = ids.partition(|id| {
            let Some(t) = s.tabs.get(id) else {
                return false;
            };
            let unpinned = gone.contains(id.as_str());
            if !shared && !unpinned {
                return false;
            }
            let value = records.record(&format!("{OPEN_TAB}{}", t.pin_key()));
            match open_tab_value(value.map(|r| &r.v)) {
                Some(v) => {
                    let Some(group) = &v.g else { return false };
                    let inside = tree.shown_around(group).contains(&key);
                    if !inside && unpinned && groups.contains_key(group) {
                        moved.insert(t.pin_key().to_owned(), v);
                    }
                    inside
                }
                None => unpinned && !(shared && syncs_as_open_tab(&t.url)),
            }
        });
        if open.is_empty() {
            continue;
        }
        let mut regular = (*folder).clone();
        regular.pinned = false;
        regular.tab_ids = open;
        let groups = Arc::make_mut(&mut s.groups);
        if !mirrored.is_empty() {
            regular.id = new_group_id();
            regular.pin_key = Some(key.to_owned());
            Arc::make_mut(&mut groups[&folder.id]).tab_ids = mirrored;
        }
        kept.insert(folder.id.clone(), regular.id.clone());
        groups.insert(regular.id.clone(), Arc::new(regular));
    }
    for id in kept.values() {
        let child = &s.groups[id];
        if let Some(parent) = child.parent_id.as_ref().and_then(|p| s.groups.get(p))
            && parent.pinned
        {
            let twin = kept.get(&parent.id).cloned();
            Arc::make_mut(&mut Arc::make_mut(&mut s.groups)[id]).parent_id = twin;
        }
    }
    RegularFolders {
        kept: kept.into_values().collect(),
        moved,
        groups,
    }
}
