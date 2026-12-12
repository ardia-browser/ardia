#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions
)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod bookmarks;
pub mod db;
pub mod downloads;
pub mod error;
pub mod history;
pub mod ids;
pub mod legacy;
pub mod navigation;
pub mod outbox;
pub mod rows;
pub mod schema;
pub mod settings;
pub mod tabs;
mod writer;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};

use ardia_omnibox::safety::{LONGEST_TITLE, clamp_text, is_clean_id, is_clean_url};

pub use crate::db::{DATABASE_FILE, Database, set_aside_damaged};
pub use crate::error::{StoreError, StoreResult};
pub use crate::settings::{SettingKey, SettingValue};
pub use crate::tabs::{
    AutoArchiveInterval, Delta, IncomingTab, OpenRequest, SharedTab, Tab, TabOrigin, TabPatch,
    TabSpaces, TabsData,
};

pub const LONGEST_TAB_STATE: usize = 8 * 1024 * 1024;
const LONGEST_SNAPSHOT_NAME: usize = 1024;
const LONGEST_THEME_COLOR: usize = 32;
const MOST_LISTED_CHANGES: usize = 1000;

#[derive(Clone, Debug, PartialEq)]
pub enum StoreEvent {
    TabsChanged { revision: u64 },
    HistoryChanged { change: history::HistoryChange },
    BookmarksChanged,
    DownloadsChanged { change: downloads::DownloadsChange },
    SettingsChanged { keys: Vec<SettingKey> },
    Problem { error: StoreError },
}

pub type Listener = Arc<dyn Fn(StoreEvent) + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum TabAction {
    Open {
        request: OpenRequest,
    },
    Select {
        id: Option<String>,
    },
    Update {
        id: String,
        patch: TabPatch,
    },
    Close {
        id: String,
    },
    Archive {
        ids: Vec<String>,
        undoable: bool,
    },
    ClosePrivate {
        ids: Vec<String>,
    },
    CloseAllPrivate,
    CloseAll,
    ForgetAll,
    ReopenLastClosed,
    RestoreArchived {
        id: String,
    },
    DeleteArchived {
        ids: Vec<String>,
    },
    ClearArchive,
    MoveToSpace {
        id: String,
        space_id: Option<String>,
    },
    MoveTabsToSpace {
        ids: Vec<String>,
        space_id: Option<String>,
    },
    Move {
        id: String,
        before: Option<String>,
    },
    RunAutoArchive {
        interval: AutoArchiveInterval,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabsOutcome {
    pub revision: u64,
    pub delta: Delta,
    pub opened: Option<Tab>,
    pub reopened: Vec<String>,
    pub selected_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabsSnapshot {
    pub revision: u64,
    pub open: Vec<Tab>,
    pub privates: Vec<Tab>,
    pub selected_id: Option<String>,
    pub archived_count: u64,
    pub can_reopen: bool,
    pub spaces: TabSpaces,
}

pub struct Store {
    db: Database,
    data_dir: PathBuf,
    tabs: Mutex<TabsData>,
    settings: RwLock<settings::Settings>,
    revision: AtomicU64,
    commits: Mutex<navigation::Commits>,
    listener: Listener,
}

fn check_id(id: &str) -> StoreResult<()> {
    if is_clean_id(id) {
        Ok(())
    } else {
        Err(StoreError::Invalid("id"))
    }
}

fn check_url(url: &str) -> StoreResult<()> {
    if !url.is_empty() && is_clean_url(url) {
        Ok(())
    } else {
        Err(StoreError::Invalid("url"))
    }
}

fn clean_request(request: OpenRequest) -> StoreResult<OpenRequest> {
    check_url(&request.url)?;
    for id in [&request.after, &request.space_id, &request.pinned_key]
        .into_iter()
        .flatten()
    {
        check_id(id)?;
    }
    if let Some(received) = &request.received {
        check_id(&received.key)?;
        if let Some(device) = &received.from_device {
            check_id(device)?;
        }
    }
    Ok(OpenRequest {
        title: request.title.map(|title| clamp_text(&title, LONGEST_TITLE)),
        ..request
    })
}

fn clean_patch(patch: TabPatch) -> StoreResult<TabPatch> {
    if let Some(url) = &patch.url {
        check_url(url)?;
    }
    if let Some(pinned) = &patch.pinned_key {
        check_id(pinned)?;
    }
    let favicon_url = match patch.favicon_url {
        Some(url) if tabs::is_syncable_url(&url) && is_clean_url(&url) => Some(url),
        Some(_) => return Err(StoreError::Invalid("favicon url")),
        None => None,
    };
    let theme_color = match patch.theme_color {
        Some(color)
            if color.len() <= LONGEST_THEME_COLOR
                && color.chars().all(|c| c.is_ascii_graphic()) =>
        {
            Some(color)
        }
        Some(_) => return Err(StoreError::Invalid("theme color")),
        None => None,
    };
    let snapshot_file = match patch.snapshot_file {
        Some(name) if name.len() <= LONGEST_SNAPSHOT_NAME && is_clean_url(&name) => Some(name),
        Some(_) => return Err(StoreError::Invalid("snapshot file")),
        None => None,
    };
    Ok(TabPatch {
        title: patch.title.map(|title| clamp_text(&title, LONGEST_TITLE)),
        favicon_url,
        theme_color,
        snapshot_file,
        ..patch
    })
}

impl Store {
    pub fn open(data_dir: &Path, quick_check: bool, listener: Listener) -> StoreResult<Self> {
        let path = data_dir.join(DATABASE_FILE);
        let problem_listener = Arc::clone(&listener);
        let on_error: Arc<dyn Fn(&StoreError) + Send + Sync> =
            Arc::new(move |error: &StoreError| {
                problem_listener(StoreEvent::Problem {
                    error: error.clone(),
                });
            });
        let db = Database::open(&path, quick_check, on_error)?;
        let (open, archived, loaded) = db.read(|conn| {
            Ok((
                rows::open_tabs(conn)?,
                rows::archived_count(conn)?,
                settings::Settings::load(conn)?,
            ))
        })?;
        let now = now_ms();
        db.writer().enqueue(move |tx| {
            downloads::interrupt_running(tx, now)?;
            Ok(())
        })?;
        Ok(Self {
            db,
            data_dir: data_dir.to_path_buf(),
            tabs: Mutex::new(TabsData::launch(open, archived)),
            settings: RwLock::new(loaded),
            revision: AtomicU64::new(1),
            commits: Mutex::new(navigation::Commits::default()),
            listener,
        })
    }

    #[must_use]
    pub fn database(&self) -> &Database {
        &self.db
    }

    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn emit(&self, event: StoreEvent) {
        (self.listener)(event);
    }

    fn persist(&self, delta: &Delta) -> StoreResult<()> {
        if delta.put.is_empty() && delta.remove.is_empty() && !delta.clear_archived {
            return Ok(());
        }
        let put = delta.put.clone();
        let remove = delta.remove.clone();
        let clear = delta.clear_archived;
        self.db.writer().enqueue(move |tx| {
            if clear {
                let keep: Vec<String> = put.iter().map(|t| t.id.clone()).collect();
                rows::clear_archived(tx, &keep)?;
            }
            for tab in &put {
                rows::put_tab(tx, tab)?;
            }
            for id in &remove {
                rows::remove_tab(tx, id)?;
            }
            Ok(())
        })
    }

    fn finish(
        &self,
        data: &TabsData,
        delta: Delta,
        opened: Option<Tab>,
        reopened: Vec<String>,
    ) -> StoreResult<TabsOutcome> {
        let changed = !delta.is_empty() || opened.is_some();
        self.persist(&delta)?;
        let revision = if changed {
            self.revision
                .fetch_add(1, Ordering::AcqRel)
                .saturating_add(1)
        } else {
            self.revision.load(Ordering::Acquire)
        };
        if changed {
            self.emit(StoreEvent::TabsChanged { revision });
        }
        Ok(TabsOutcome {
            revision,
            delta,
            opened,
            reopened,
            selected_id: data.selected_id.clone(),
        })
    }

    fn archived_from_db(&self, id: &str) -> StoreResult<Option<Tab>> {
        self.db.writer().flush()?;
        self.db.read(|conn| rows::archived_tab(conn, id))
    }

    pub fn apply(&self, action: TabAction, now: i64) -> StoreResult<TabsOutcome> {
        let restoring = match &action {
            TabAction::RestoreArchived { id } => {
                check_id(id)?;
                let cached = self
                    .tabs
                    .lock()
                    .archive
                    .iter()
                    .flatten()
                    .find(|t| &t.id == id)
                    .cloned();
                match cached {
                    Some(tab) => Some(tab),
                    None => self.archived_from_db(id)?,
                }
            }
            _ => None,
        };
        let mut data = self.tabs.lock();
        let mut delta = Delta::default();
        let mut opened = None;
        let mut reopened = Vec::new();
        match action {
            TabAction::Open { request } => {
                let request = clean_request(request)?;
                opened = Some(data.open_tab(&request, now, ids::new_tab_id(), &mut delta));
            }
            TabAction::Select { id } => {
                if let Some(id) = &id {
                    check_id(id)?;
                    if !data
                        .open
                        .iter()
                        .chain(data.privates.iter())
                        .any(|t| &t.id == id)
                    {
                        return Err(StoreError::Invalid("tab"));
                    }
                }
                data.select(id.as_deref(), now, &mut delta);
            }
            TabAction::Update { id, patch } => {
                check_id(&id)?;
                data.update(&id, &clean_patch(patch)?, &mut delta);
            }
            TabAction::Close { id } => data.close_tab(&id, now, &mut delta),
            TabAction::Archive { ids, undoable } => {
                data.archive_tabs(&ids, undoable, now, &mut delta);
            }
            TabAction::ClosePrivate { ids } => data.close_private_tabs(&ids, &mut delta),
            TabAction::CloseAllPrivate => data.close_all_private(&mut delta),
            TabAction::CloseAll => data.close_all(now, &mut delta),
            TabAction::ForgetAll => data.forget_all(&mut delta),
            TabAction::ReopenLastClosed => reopened = data.reopen_last_closed(now, &mut delta),
            TabAction::RestoreArchived { .. } => {
                if let Some(tab) = restoring {
                    let id = tab.id.clone();
                    if data.restore_archived(tab, now, &mut delta) {
                        reopened.push(id);
                    }
                }
            }
            TabAction::DeleteArchived { ids } => data.delete_archived(&ids, &mut delta),
            TabAction::ClearArchive => data.clear_archive(&mut delta),
            TabAction::MoveToSpace { id, space_id } => {
                if let Some(space) = &space_id {
                    check_id(space)?;
                }
                data.move_to_space(&id, space_id, &mut delta);
            }
            TabAction::MoveTabsToSpace { ids, space_id } => {
                if let Some(space) = &space_id {
                    check_id(space)?;
                }
                if ids.len() > tabs::MOST_MOVED_TABS {
                    return Err(StoreError::Invalid("tab ids"));
                }
                data.move_tabs_to_space(&ids, space_id.as_ref(), &mut delta);
            }
            TabAction::Move { id, before } => data.move_tab(&id, before.as_deref(), &mut delta),
            TabAction::RunAutoArchive { interval } => {
                data.run_auto_archive(interval, now, &mut delta);
            }
        }
        self.finish(&data, delta, opened, reopened)
    }

    pub fn commit_navigation(
        &self,
        commit: navigation::NavigationCommit,
    ) -> StoreResult<navigation::NavigationOutcome> {
        check_id(&commit.tab_id)?;
        check_url(&commit.url)?;
        let commit = navigation::NavigationCommit {
            title: clamp_text(commit.title.trim(), LONGEST_TITLE),
            favicon_url: commit
                .favicon_url
                .filter(|url| tabs::is_syncable_url(url) && is_clean_url(url)),
            ..commit
        };
        let (outcome, tab_changed, tab) = {
            let mut data = self.tabs.lock();
            let Some(tab) = data
                .open
                .iter()
                .chain(data.privates.iter())
                .find(|t| t.id == commit.tab_id)
                .cloned()
            else {
                return Err(StoreError::Invalid("tab"));
            };
            let patch = TabPatch {
                url: Some(commit.url.clone()),
                title: (!commit.title.is_empty()).then(|| commit.title.clone()),
                favicon_url: commit.favicon_url.clone(),
                ..TabPatch::default()
            };
            let mut delta = Delta::default();
            let changed = data.update(&commit.tab_id, &patch, &mut delta);
            let mut outcome = self.finish(&data, delta, None, Vec::new())?;
            if changed && outcome.delta.is_empty() {
                outcome.revision = self
                    .revision
                    .fetch_add(1, Ordering::AcqRel)
                    .saturating_add(1);
                self.emit(StoreEvent::TabsChanged {
                    revision: outcome.revision,
                });
            }
            (outcome, changed, tab)
        };
        let mut commits = self.commits.lock();
        let keeps_history = !tab.is_private && history::keeps_url(&commit.url);
        let visit_id = match commits.step(&commit, keeps_history) {
            navigation::VisitStep::Record => self
                .record_visit(&history::VisitInput {
                    url: commit.url.clone(),
                    title: commit.title.clone(),
                    transition: commit.transition,
                    space_id: tab.space_id,
                    visited_ms: commit.committed_ms,
                    is_private: false,
                })?
                .map(|visit| visit.id),
            navigation::VisitStep::Amend { id, url, title } => {
                self.amend_visit(
                    id,
                    url.then(|| commit.url.clone()),
                    title.then(|| commit.title.clone()),
                )?;
                Some(id)
            }
            navigation::VisitStep::Nothing => None,
        };
        commits.remember(&commit, visit_id, || {
            let data = self.tabs.lock();
            data.open
                .iter()
                .chain(data.privates.iter())
                .map(|t| t.id.clone())
                .collect()
        });
        let visit_id = commits.get(&commit.tab_id).and_then(|c| c.visit_id);
        Ok(navigation::NavigationOutcome {
            revision: outcome.revision,
            tab_changed,
            visit_id,
            navigation: navigation::TabNavigation {
                can_go_back: commit.can_go_back,
                can_go_forward: commit.can_go_forward,
            },
        })
    }

    #[must_use]
    pub fn navigation_of(&self, tab_id: &str) -> Option<navigation::TabNavigation> {
        self.commits.lock().get(tab_id).map(|c| c.navigation)
    }

    pub fn set_spaces(&self, spaces: TabSpaces) -> StoreResult<u64> {
        if spaces.known.len() > tabs::MOST_SPACES {
            return Err(StoreError::Invalid("spaces"));
        }
        for id in spaces
            .current
            .iter()
            .chain(spaces.default_id.iter())
            .chain(spaces.known.iter())
        {
            check_id(id)?;
        }
        let mut data = self.tabs.lock();
        if data.set_spaces(spaces) {
            let revision = self
                .revision
                .fetch_add(1, Ordering::AcqRel)
                .saturating_add(1);
            self.emit(StoreEvent::TabsChanged { revision });
            return Ok(revision);
        }
        Ok(self.revision.load(Ordering::Acquire))
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn snapshot(&self) -> TabsSnapshot {
        let data = self.tabs.lock();
        TabsSnapshot {
            revision: self.revision.load(Ordering::Acquire),
            open: data.open.clone(),
            privates: data.privates.clone(),
            selected_id: data.selected_id.clone(),
            archived_count: data.archived_count,
            can_reopen: !data.undo.is_empty(),
            spaces: data.spaces.clone(),
        }
    }

    #[must_use]
    pub fn spaces(&self) -> TabSpaces {
        self.tabs.lock().spaces.clone()
    }

    #[must_use]
    pub fn deck_order(&self) -> Vec<Tab> {
        self.tabs.lock().deck_order()
    }

    pub fn receive_tabs(&self, incoming: &[IncomingTab], now: i64) -> StoreResult<TabsOutcome> {
        let incoming: Vec<IncomingTab> = incoming
            .iter()
            .filter(|t| {
                is_clean_id(&t.key)
                    && is_clean_url(&t.url)
                    && t.space_id.as_deref().is_none_or(is_clean_id)
            })
            .map(|t| IncomingTab {
                title: clamp_text(&t.title, LONGEST_TITLE),
                from_device: t.from_device.clone().filter(|d| is_clean_id(d)),
                ..t.clone()
            })
            .collect();
        let keys: Vec<String> = incoming.iter().map(|t| t.key.clone()).collect();
        self.db.writer().flush()?;
        let known = self
            .db
            .read(|conn| rows::known_received_keys(conn, &keys))?;
        let mut data = self.tabs.lock();
        let mut delta = Delta::default();
        let mut make_id = ids::new_tab_id;
        let opened = data.receive_tabs(&incoming, &known, now, &mut make_id, &mut delta);
        let reopened = opened.into_iter().map(|t| t.id).collect();
        self.finish(&data, delta, None, reopened)
    }

    pub fn add_shared_tab(&self, shared: &SharedTab, now: i64) -> StoreResult<TabsOutcome> {
        check_id(&shared.key)?;
        check_url(&shared.url)?;
        if let Some(space) = &shared.space_id {
            check_id(space)?;
        }
        let shared = SharedTab {
            title: clamp_text(&shared.title, LONGEST_TITLE),
            ..shared.clone()
        };
        self.db.writer().flush()?;
        let key = [shared.key.clone()];
        let known: HashSet<String> = self.db.read(|conn| rows::known_received_keys(conn, &key))?;
        let mut data = self.tabs.lock();
        let mut delta = Delta::default();
        let opened = data.add_shared_tab(&shared, &known, now, ids::new_tab_id(), &mut delta);
        self.finish(&data, delta, opened, Vec::new())
    }

    pub fn prune_archive(&self, now: i64) -> StoreResult<TabsOutcome> {
        self.db.writer().flush()?;
        let cutoff = now.saturating_sub(tabs::ARCHIVE_RETENTION_MS);
        let expired = self
            .db
            .read(|conn| rows::expired_archived_ids(conn, cutoff, tabs::ARCHIVE_LIMIT))?;
        self.apply(TabAction::DeleteArchived { ids: expired }, now)
    }

    pub fn archive_page(
        &self,
        before: Option<&rows::ArchiveCursor>,
        query: &str,
        space_id: Option<&str>,
        limit: u32,
    ) -> StoreResult<Vec<Tab>> {
        if let Some(space) = space_id {
            check_id(space)?;
        }
        let spaces = self.spaces();
        let space = space_id.map(|id| rows::SpaceFilter {
            id,
            unassigned: (spaces.default_id.as_deref() == Some(id))
                .then_some(spaces.known.as_slice()),
        });
        self.db.writer().flush()?;
        let words = history::search_words(query);
        self.db
            .read(|conn| rows::archive_page(conn, before, &words, space.as_ref(), limit))
    }

    #[must_use]
    pub fn recently_closed(&self, limit: u32) -> Vec<Tab> {
        self.tabs
            .lock()
            .recently_closed(usize::try_from(limit).unwrap_or(usize::MAX))
    }

    pub fn save_tab_state(&self, id: &str, state: Vec<u8>) -> StoreResult<()> {
        check_id(id)?;
        if state.len() > LONGEST_TAB_STATE {
            return Err(StoreError::TooLarge {
                field: "tab state",
                limit: u64::try_from(LONGEST_TAB_STATE).unwrap_or(u64::MAX),
            });
        }
        {
            let data = self.tabs.lock();
            if data.is_private_tab(id) || data.find(id).is_none() {
                return Ok(());
            }
        }
        let id = id.to_owned();
        let state = Arc::new(state);
        self.db
            .writer()
            .enqueue(move |tx| rows::save_state(tx, &id, Some(state.as_slice())))
    }

    pub fn load_tab_state(&self, id: &str) -> StoreResult<Option<Vec<u8>>> {
        check_id(id)?;
        if self.tabs.lock().is_private_tab(id) {
            return Ok(None);
        }
        self.db.writer().flush()?;
        self.db.read(|conn| rows::load_state(conn, id))
    }

    pub fn record_visit(&self, visit: &history::VisitInput) -> StoreResult<Option<history::Visit>> {
        if visit.is_private || !history::keeps_url(&visit.url) {
            return Ok(None);
        }
        if let Some(space) = &visit.space_id {
            check_id(space)?;
        }
        let visit = visit.clone();
        let recorded = self.db.write(move |tx| history::record(tx, &visit))?;
        if let Some(visit) = &recorded {
            self.emit(StoreEvent::HistoryChanged {
                change: history::HistoryChange::Added {
                    visit: visit.clone(),
                },
            });
        }
        Ok(recorded)
    }

    pub fn amend_visit(
        &self,
        id: i64,
        url: Option<String>,
        title: Option<String>,
    ) -> StoreResult<bool> {
        let previous = self
            .db
            .write(move |tx| history::amend(tx, id, url.as_deref(), title.as_deref()))?;
        let Some(previous_url) = previous else {
            return Ok(false);
        };
        self.db.writer().flush()?;
        let change = match self.db.read(|conn| history::by_id(conn, id))? {
            Some(visit) => history::HistoryChange::Amended {
                visit,
                previous_url,
            },
            None => history::HistoryChange::Reset,
        };
        self.emit(StoreEvent::HistoryChanged { change });
        Ok(true)
    }

    pub fn history_page(
        &self,
        before: Option<history::VisitCursor>,
        query: &str,
        limit: u32,
    ) -> StoreResult<Vec<history::Visit>> {
        let words = history::search_words(query);
        self.db
            .read(|conn| history::page(conn, before, &words, limit))
    }

    pub fn history_days(
        &self,
        before: Option<history::VisitCursor>,
        query: &str,
        limit: u32,
        utc_offset_ms: i64,
    ) -> StoreResult<history::HistoryDays> {
        let visits = self.history_page(before, query, limit)?;
        let full = limit > 0 && visits.len() >= usize::try_from(limit).unwrap_or(usize::MAX);
        Ok(history::group_by_day(visits, utc_offset_ms, full))
    }

    pub fn delete_visits(&self, ids: Vec<i64>) -> StoreResult<u64> {
        let removed = self.db.write(move |tx| history::delete_visits(tx, &ids))?;
        let count = u64::try_from(removed.len()).unwrap_or(u64::MAX);
        if !removed.is_empty() {
            self.emit(StoreEvent::HistoryChanged {
                change: history::HistoryChange::RemovedVisits { ids: removed },
            });
        }
        Ok(count)
    }

    pub fn history_summary(&self, limit: u32) -> StoreResult<Vec<history::HistoryRow>> {
        self.db.read(|conn| history::summary(conn, limit))
    }

    pub fn history_summary_of(&self, url: &str) -> StoreResult<Option<history::HistoryRow>> {
        self.db.read(|conn| history::summary_of(conn, url))
    }

    pub fn delete_history_urls(
        &self,
        urls: Vec<String>,
        space: Option<Option<String>>,
    ) -> StoreResult<u64> {
        let change = if space.is_none() && urls.len() <= MOST_LISTED_CHANGES {
            history::HistoryChange::RemovedUrls { urls: urls.clone() }
        } else {
            history::HistoryChange::Reset
        };
        let removed = self.db.write(move |tx| {
            history::delete_urls(tx, &urls, space.as_ref().map(Option::as_deref))
        })?;
        self.emit(StoreEvent::HistoryChanged { change });
        Ok(removed)
    }

    pub fn delete_history_range(&self, from_ms: i64, to_ms: i64) -> StoreResult<u64> {
        let removed = self
            .db
            .write(move |tx| history::delete_range(tx, from_ms, to_ms))?;
        self.emit(StoreEvent::HistoryChanged {
            change: history::HistoryChange::RemovedRange { from_ms, to_ms },
        });
        Ok(removed)
    }

    pub fn clear_history(&self) -> StoreResult<u64> {
        let removed = self.db.write(history::delete_all)?;
        self.emit(StoreEvent::HistoryChanged {
            change: history::HistoryChange::Reset,
        });
        Ok(removed)
    }

    pub fn prune_history(&self, now: i64) -> StoreResult<u64> {
        let cutoff = now.saturating_sub(history::HISTORY_RETENTION_MS);
        let removed = self.db.write(move |tx| history::prune_before(tx, cutoff))?;
        if removed > 0 {
            self.emit(StoreEvent::HistoryChanged {
                change: history::HistoryChange::RemovedRange {
                    from_ms: i64::MIN,
                    to_ms: cutoff,
                },
            });
        }
        Ok(removed)
    }

    pub fn replace_bookmarks(
        &self,
        space_id: Option<String>,
        items: Vec<bookmarks::Bookmark>,
    ) -> StoreResult<u64> {
        if let Some(space) = &space_id {
            check_id(space)?;
        }
        let stored = self
            .db
            .write(move |tx| bookmarks::replace_space(tx, space_id.as_deref(), &items))?;
        self.emit(StoreEvent::BookmarksChanged);
        Ok(stored)
    }

    pub fn bookmark_children(
        &self,
        space_id: Option<&str>,
        parent_id: Option<&str>,
    ) -> StoreResult<Vec<bookmarks::Bookmark>> {
        self.db
            .read(|conn| bookmarks::children(conn, space_id, parent_id))
    }

    pub fn search_bookmarks(
        &self,
        query: &str,
        limit: u32,
    ) -> StoreResult<Vec<bookmarks::Bookmark>> {
        self.db.read(|conn| bookmarks::search(conn, query, limit))
    }

    pub fn bookmark_urls(&self, limit: u32) -> StoreResult<Vec<(String, String)>> {
        self.db.read(|conn| bookmarks::all_urls(conn, limit))
    }

    pub fn put_download(
        &self,
        record: &downloads::DownloadRecord,
    ) -> StoreResult<downloads::DownloadRecord> {
        let record = record.clone();
        let stored = self.db.write(move |tx| downloads::put(tx, &record))?;
        self.emit(StoreEvent::DownloadsChanged {
            change: downloads::DownloadsChange::Put {
                record: stored.clone(),
            },
        });
        Ok(stored)
    }

    pub fn downloads(&self, limit: u32) -> StoreResult<Vec<downloads::DownloadRecord>> {
        self.db.writer().flush()?;
        self.db.read(|conn| downloads::list(conn, limit))
    }

    pub fn downloads_page(
        &self,
        before: Option<&downloads::DownloadCursor>,
        limit: u32,
    ) -> StoreResult<Vec<downloads::DownloadRecord>> {
        self.db.writer().flush()?;
        self.db.read(|conn| downloads::page(conn, before, limit))
    }

    pub fn remove_downloads(&self, ids: Vec<String>) -> StoreResult<u64> {
        let listed = ids.clone();
        let removed = self.db.write(move |tx| downloads::remove(tx, &ids))?;
        self.emit(StoreEvent::DownloadsChanged {
            change: downloads::DownloadsChange::Removed { ids: listed },
        });
        Ok(removed)
    }

    #[must_use]
    pub fn setting(&self, key: SettingKey) -> SettingValue {
        self.settings.read().get(key)
    }

    #[must_use]
    pub fn all_settings(&self) -> Vec<(SettingKey, SettingValue, bool)> {
        self.settings.read().all()
    }

    pub fn set_setting(&self, key: SettingKey, value: &SettingValue) -> StoreResult<()> {
        let stored = {
            let mut settings = self.settings.write();
            let before = settings.get(key);
            let stored = settings.set(key, value)?;
            if settings.get(key) == before && settings.is_explicit(key) == stored.is_some() {
                None
            } else {
                Some(stored)
            }
        };
        let Some(stored) = stored else {
            return Ok(());
        };
        self.db
            .writer()
            .enqueue(move |tx| settings::write_setting(tx, key, stored.as_deref()))?;
        self.emit(StoreEvent::SettingsChanged { keys: vec![key] });
        Ok(())
    }

    pub fn outbox_was_applied(&self, id: &str) -> StoreResult<bool> {
        self.db.writer().flush()?;
        self.db.read(|conn| outbox::was_applied(conn, id))
    }

    pub fn outbox_mark_applied(&self, id: &str, now: i64) -> StoreResult<()> {
        let id = id.to_owned();
        self.db.write(move |tx| outbox::mark_applied(tx, &id, now))
    }

    pub fn import_legacy(&self, source: &Path, now: i64) -> StoreResult<legacy::ImportOutcome> {
        self.db.writer().flush()?;
        let outcome = legacy::import(&self.db, source, &self.data_dir, now)?;
        if let legacy::ImportOutcome::Imported(_) = &outcome {
            let (open, archived, loaded) = self.db.read(|conn| {
                Ok((
                    rows::open_tabs(conn)?,
                    rows::archived_count(conn)?,
                    settings::Settings::load(conn)?,
                ))
            })?;
            {
                let mut data = self.tabs.lock();
                let privates = std::mem::take(&mut data.privates);
                let spaces = data.spaces.clone();
                let selected_private = data
                    .selected_id
                    .clone()
                    .filter(|id| privates.iter().any(|t| &t.id == id));
                let mut fresh = TabsData::launch(open, archived);
                fresh.privates = privates;
                fresh.set_spaces(spaces);
                if selected_private.is_some() {
                    fresh.selected_id = selected_private;
                }
                *data = fresh;
            }
            *self.settings.write() = loaded;
            let revision = self
                .revision
                .fetch_add(1, Ordering::AcqRel)
                .saturating_add(1);
            self.emit(StoreEvent::TabsChanged { revision });
            self.emit(StoreEvent::HistoryChanged {
                change: history::HistoryChange::Reset,
            });
            self.emit(StoreEvent::SettingsChanged {
                keys: SettingKey::ALL.to_vec(),
            });
        }
        Ok(outcome)
    }

    pub fn checkpoint(&self) -> StoreResult<()> {
        self.db.checkpoint()
    }

    pub fn flush(&self) -> StoreResult<()> {
        self.db.writer().flush()
    }

    pub fn trim_memory(&self) {
        self.db.trim_memory();
    }

    pub fn close(&self) -> StoreResult<()> {
        self.db.close()
    }
}

#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
