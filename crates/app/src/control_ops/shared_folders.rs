use std::sync::Arc;

use serde_json::{Value, json};
use state::group_names::{Member, group_label};
use state::groups::TabGroup;
use state::shared_folders::BaseEntry;
use state::{BrowserState, GroupId, ProfileId};
use ui::host_data::SharedFolderState;

use super::kit::now;
use super::schema;
use super::table::{SocketMethod, method};
use crate::control_methods::eligible_kind;
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;
use crate::shared_folders::SharedFolders;

pub(crate) enum FolderGuard {
    Loading,
    Ready(Arc<SharedFolders>),
    Unavailable,
}

impl FolderGuard {
    pub(crate) fn new(c: &AppCoordinator) -> Self {
        let bridge = c.bridge.lock();
        if let Some(folders) = &bridge.shared_folders {
            Self::Ready(folders.clone())
        } else if bridge.sync_engine.is_none()
            && !bridge.sync_init.closed
            && crate::sync_engine::ui_bridge::can_build(c)
        {
            Self::Loading
        } else {
            Self::Unavailable
        }
    }

    pub(crate) fn message(&self, reason: String) -> String {
        match self {
            Self::Loading => {
                "Ardia is still checking shared folders. Please try again shortly.".into()
            }
            _ => reason,
        }
    }

    pub(crate) fn protects(&self, s: &BrowserState, group: &GroupId) -> bool {
        match self {
            Self::Loading => s
                .groups
                .get(group)
                .is_some_and(|g| g.pinned && g.parent_id.is_none()),
            Self::Ready(folders) => {
                crate::shared_folders::shared_group_of(s, folders, group).is_some()
            }
            Self::Unavailable => false,
        }
    }

    fn protects_key(&self, profile: &ProfileId, key: &str) -> bool {
        match self {
            Self::Loading => true,
            Self::Ready(folders) => folders.bound(profile, key).is_some(),
            Self::Unavailable => false,
        }
    }

    pub(super) fn for_profile(
        c: &AppCoordinator,
        s: &BrowserState,
        id: &ProfileId,
    ) -> Option<Self> {
        let guard = Self::new(c);
        let live = s
            .groups
            .values()
            .any(|g| g.profile_id == *id && guard.protects(s, &g.id));
        let parked = || {
            s.persisted.parked_pins.get(id).is_some_and(|pins| {
                pins.groups
                    .iter()
                    .any(|g| g.parent_id.is_none() && guard.protects_key(id, &g.id))
            })
        };
        (live || parked()).then_some(guard)
    }

    pub(super) fn for_route(
        c: &AppCoordinator,
        s: &BrowserState,
        profile: &ProfileId,
        key: &str,
    ) -> Option<Self> {
        let guard = Self::new(c);
        if s.groups.values().any(|g| {
            g.profile_id == *profile && g.pin_key() == key && guard.root(s, g.id.as_str()).is_some()
        }) {
            return Some(guard);
        }
        let groups = &s.persisted.parked_pins.get(profile)?.groups;
        let mut at = key;
        for _ in 0..groups.len() {
            let group = groups.iter().find(|g| g.id == at)?;
            let Some(parent) = &group.parent_id else {
                return guard.protects_key(profile, at).then_some(guard);
            };
            at = parent;
        }
        None
    }

    pub(crate) fn root(&self, s: &BrowserState, group: &str) -> Option<GroupId> {
        let root = state::groups::root(&s.groups, group)?;
        self.protects(s, &root).then_some(root)
    }

    pub(crate) fn tab_root(&self, s: &BrowserState, tab: &str) -> Option<GroupId> {
        let group = state::groups::innermost_group_of(&s.groups, tab)?;
        self.root(s, group.as_str())
    }
}

fn link_count(base: &[BaseEntry]) -> usize {
    base.iter()
        .map(|b| match b {
            BaseEntry::Link { .. } => 1,
            BaseEntry::Dir { children, .. } => link_count(children),
        })
        .sum()
}

fn groups_for<'a>(s: &'a BrowserState, profile: &ProfileId, key: &str) -> Vec<&'a TabGroup> {
    s.groups
        .values()
        .map(|g| g.as_ref())
        .filter(|g| {
            g.profile_id == *profile
                && g.pinned
                && g.parent_id.is_none()
                && g.pin_key() == key
                && eligible_kind(s, g.window_id.as_str()) == Some("normal")
        })
        .collect()
}

fn label(s: &BrowserState, g: &TabGroup) -> String {
    let tabs: Vec<_> = g
        .tab_ids
        .iter()
        .filter_map(|id| s.tab(id.as_str()))
        .collect();
    let members: Vec<Member> = tabs
        .iter()
        .map(|t| Member {
            url: &t.url,
            title: &t.title,
        })
        .collect();
    group_label(&g.name, &members)
}

fn state_of(state: &SharedFolderState) -> (&'static str, u32, Option<String>) {
    match state {
        SharedFolderState::Syncing => ("syncing", 0, None),
        SharedFolderState::Synced => ("synced", 0, None),
        SharedFolderState::Waiting(n) => ("waiting", *n, None),
        SharedFolderState::Paused => ("paused", 0, None),
        SharedFolderState::Missing => ("missing", 0, None),
        SharedFolderState::Error(e) => ("error", 0, Some(e.clone())),
    }
}

fn list(c: &AppCoordinator, _: u64, _: &Value) -> Result<Value, ControlError> {
    let Some(folders) = crate::sync_engine::ui_bridge::shared_folders(c) else {
        return Ok(json!([]));
    };
    let s = now(c);
    let rows = folders
        .statuses()
        .into_iter()
        .filter(|st| !st.profile_id.is_incognito() && s.profiles.contains_key(&st.profile_id))
        .map(|st| {
            let groups = groups_for(&s, &st.profile_id, &st.group_key);
            let bound = folders.bound(&st.profile_id, &st.group_key);
            let name = groups.first().map_or_else(
                || state::omnibox::local_file::last_path_component(&st.path).to_owned(),
                |g| label(&s, g),
            );
            let (state, waiting, error) = state_of(&st.state);
            json!({
                "profile": st.profile_id,
                "key": st.group_key,
                "groups": groups.iter().map(|g| g.id.clone()).collect::<Vec<_>>(),
                "name": name,
                "path": st.path,
                "url": crate::shared_folders::file_url_of(&st.path),
                "links": bound.as_ref().map_or(0, |f| link_count(&f.base)),
                "state": state,
                "waiting": waiting,
                "error": error,
                "addedAt": st.added_at,
            })
        })
        .collect();
    Ok(Value::Array(rows))
}

pub const METHODS: &[SocketMethod] = &[method! {
    "sharedFolders.list", false, Now(list), "[{profile, key, groups, name, path, url, links, state, waiting, error, addedAt}]",
    "Sidebar folders backed by a folder on disk (shared through iCloud Drive or another synced folder), with their sync state",
    schema::empty()
}];
