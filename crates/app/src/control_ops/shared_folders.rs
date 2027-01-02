use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::{Value, json};
use state::actions::{Action, ActionError, NewTab};
use state::commands::Command;
use state::group_names::{Member, group_label};
use state::groups::TabGroup;
use state::shared_folders::{BaseEntry, LocalEntry, group_name, local_folder};
use state::{BrowserState, GroupId, IdGen, ProfileId, TabId, WindowId};
use ui::host_data::SharedFolderState;

use super::kit::{failed, now, refused};
use super::schema;
use super::table::{SocketMethod, method};
use crate::control_methods::eligible_kind;
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;
use crate::shared_folders::{Place, SharedFolders, folder_place};

thread_local! {
    static COMMAND: RefCell<Option<Option<ControlError>>> = const { RefCell::new(None) };
}

struct Outer(Option<Option<ControlError>>);

impl Drop for Outer {
    fn drop(&mut self) {
        COMMAND.set(self.0.take());
    }
}

pub(crate) fn guarding<T, E: From<ControlError>>(
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let _outer = Outer(COMMAND.replace(Some(None)));
    let answer = run();
    match COMMAND.take().flatten() {
        Some(refusal) => Err(refusal.into()),
        None => answer,
    }
}

fn guarded() -> bool {
    COMMAND.with_borrow(Option::is_some)
}

pub(crate) fn checked_again_by_window(command: &str) -> bool {
    guarded()
        && matches!(
            Command::from_key(command),
            Some(Command::CloseDuplicateTabs | Command::TidyPins | Command::NewTabInGroup)
        )
}

#[derive(PartialEq)]
struct Contents {
    name: String,
    entries: Vec<LocalEntry>,
    without_link: BTreeMap<String, Vec<String>>,
}

fn contents(
    s: &BrowserState,
    group: &GroupId,
    untitled: &HashMap<String, String>,
) -> Option<Contents> {
    let folder = local_folder(s, group, untitled)?;
    let key = |id: &TabId| s.tabs.get(id).map(|t| t.pin_key().to_owned());
    Some(Contents {
        name: group_name(s.groups.get(group)?),
        entries: folder.entries,
        without_link: folder
            .others
            .iter()
            .filter_map(|(id, tabs)| {
                let group = s.groups.get(id)?.pin_key().to_owned();
                Some((group, tabs.iter().filter_map(key).collect()))
            })
            .collect(),
    })
}

fn run_by_window(s: &BrowserState, command: &str, window: &WindowId) -> Option<Action> {
    let window = window.clone();
    match Command::from_key(command)? {
        Command::CloseDuplicateTabs => Some(Action::CloseDuplicateTabs { window }),
        Command::TidyPins => Some(Action::TidyPins { window }),
        Command::NewTabInGroup => {
            let tab = s.active_tab(window.as_str())?;
            let group = s.group_of(tab.id.as_str())?.id.clone();
            Some(Action::NewTab {
                window,
                tab: NewTab {
                    group: Some(group),
                    ..NewTab::default()
                },
            })
        }
        _ => None,
    }
}

impl AppCoordinator {
    pub(crate) fn refuse_shared_change(&self, action: &Action) -> Result<(), ActionError> {
        if !guarded()
            || matches!(action, Action::UpdatePage { .. })
            || crate::sync_engine::pin_choices::writing_from_sync()
        {
            return Ok(());
        }
        let folders = FolderGuard::new(self);
        let Some(group) = folders.changed_by(&now(self), action) else {
            return Ok(());
        };
        let refusal = folders.refusal(&group);
        COMMAND.with_borrow_mut(|command| {
            if let Some(first @ None) = command {
                *first = Some(refusal);
            }
        });
        Err(ActionError::Invalid(
            "shared folders change only from the sidebar",
        ))
    }

    pub(crate) fn refuse_shared_change_by_window(
        &self,
        command: &str,
        window: &WindowId,
    ) -> Result<(), String> {
        match run_by_window(&now(self), command, window) {
            Some(action) => self
                .refuse_shared_change(&action)
                .map_err(|problem| problem.to_string()),
            None => Ok(()),
        }
    }
}

pub(crate) enum FolderGuard {
    Loading,
    Unreadable(String),
    Ready(Arc<SharedFolders>),
    Unavailable,
}

impl FolderGuard {
    pub(crate) fn new(c: &AppCoordinator) -> Self {
        let bridge = c.bridge.lock();
        match &bridge.shared_folders {
            Some(folders) => Self::of(folders),
            None if bridge.sync_engine.is_none() && c.config.data_dir.is_some() => Self::Loading,
            None => Self::Unavailable,
        }
    }

    pub(crate) fn of(folders: &Arc<SharedFolders>) -> Self {
        match folders.unusable() {
            Some(problem) => Self::Unreadable(problem),
            None => Self::Ready(folders.clone()),
        }
    }

    pub(crate) fn message(&self, reason: String) -> String {
        match self {
            Self::Loading => {
                "Ardia is still checking shared folders. Please try again shortly.".into()
            }
            Self::Unreadable(problem) => problem.clone(),
            _ => reason,
        }
    }

    fn refusal(&self, group: &GroupId) -> ControlError {
        refused(self.message(format!(
            "Group {group} is a shared folder; {}.",
            crate::control_apply::SHARED_GROUPS_SIDEBAR_ONLY
        )))
    }

    pub(crate) fn check_tab(&self, s: &BrowserState, tab: &str) -> Result<(), ControlError> {
        self.tab_root(s, tab)
            .map_or(Ok(()), |root| Err(self.refusal(&root)))
    }

    fn changed_by(&self, s: &BrowserState, action: &Action) -> Option<GroupId> {
        let shared: Vec<&Arc<TabGroup>> = s
            .groups
            .values()
            .filter(|g| self.protects(s, &g.id))
            .collect();
        if shared.is_empty() {
            return None;
        }
        let ids = IdGen::with_launch("preview");
        let (next, _) = s
            .reduce(action.clone(), state::store::now_ms(), &ids)
            .ok()?;
        let untitled = s
            .tabs
            .values()
            .map(|t| (t.pin_key().to_owned(), String::new()))
            .collect();
        let copies = |s: &BrowserState, of: &TabGroup| -> Vec<Option<Contents>> {
            s.groups
                .values()
                .filter(|g| {
                    g.pinned
                        && g.parent_id.is_none()
                        && g.profile_id == of.profile_id
                        && g.pin_key() == of.pin_key()
                })
                .map(|g| contents(s, &g.id, &untitled))
                .collect()
        };
        let changed = |g: &TabGroup| {
            let (before, after) = (copies(s, g), copies(&next, g));
            if after.is_empty() {
                return folder_place(&next, &g.profile_id, g.pin_key()) == Place::Gone;
            }
            after.iter().any(|copy| !before.contains(copy))
        };
        shared.iter().find(|g| changed(g)).map(|g| g.id.clone())
    }

    pub(crate) fn protects(&self, s: &BrowserState, group: &GroupId) -> bool {
        match self {
            Self::Loading | Self::Unreadable(_) => s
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
            Self::Loading | Self::Unreadable(_) => true,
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
    if let Some(problem) = folders.unusable() {
        return Err(failed(problem));
    }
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
