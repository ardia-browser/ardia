use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use ardia_engine::{EngineProfileId, EngineTabId, TabAction};
use ardia_state::model::Millis;
use ardia_state::settings::Settings;
use ardia_state::{BrowserState, ProfileId, TabId};

use crate::coordinator::AppCoordinator;

pub const CHECK_EVERY_MS: Millis = 60_000;
pub const RELEASE_EVERY_MS: Millis = 60_000;
const SETTLE: Duration = Duration::from_secs(5);
const PERSONAL: &str = "";

impl crate::coordinator::Bridge {
    pub(crate) fn forget_native_profile(&mut self, profile: &ProfileId) {
        self.profiles.forget(profile);
        self.profile_keys.remove(profile);
        self.profile_paths.remove(profile);
        self.history_loaded.remove(profile);
        self.forget_extension_load(profile);
    }
}

pub fn profile_unload_delay(settings: &Settings) -> Option<Millis> {
    if !settings.memory_saver {
        return None;
    }
    settings
        .unload_profiles_after
        .minutes()
        .map(|minutes| Millis::from(minutes) * 60_000)
}

pub fn unloadable(engine_profile: &str) -> bool {
    engine_profile != PERSONAL && engine_profile != "Default" && !engine_profile.contains('@')
}

pub fn shown_engine_profiles(state: &BrowserState) -> HashSet<String> {
    state
        .windows
        .values()
        .filter_map(|window| {
            let profile = if window.profile_id.is_incognito() {
                window.profile_id.incognito_original()
            } else {
                window.profile_id.clone()
            };
            state
                .profiles
                .contains_key(&profile)
                .then(|| crate::reconcile::canonical_profile_folder(state, &profile))
        })
        .collect()
}

pub fn cli_held_engine_profiles(state: &BrowserState) -> HashSet<String> {
    crate::control_tabs::holds_left()
        .into_iter()
        .filter_map(|held| state.tab(held.tab.as_str()))
        .map(|tab| crate::reconcile::canonical_profile_folder(state, &tab.profile_id))
        .collect()
}

pub fn profiles_in_use(state: &BrowserState) -> HashSet<String> {
    let mut in_use = shown_engine_profiles(state);
    in_use.extend(cli_held_engine_profiles(state));
    in_use
}

pub fn engine_profile_count(state: &BrowserState) -> usize {
    state
        .profiles
        .keys()
        .map(|profile| crate::reconcile::canonical_profile_folder(state, profile))
        .collect::<HashSet<_>>()
        .len()
}

#[derive(Debug, Default)]
pub struct IdleProfiles {
    idle_since: HashMap<String, Millis>,
    shown: HashSet<String>,
}

impl IdleProfiles {
    pub fn note_shown(&mut self, in_use: &HashSet<String>, now: Millis) {
        for profile in self.shown.difference(in_use) {
            self.idle_since.insert(profile.clone(), now);
        }
        for profile in in_use {
            self.idle_since.remove(profile);
        }
        self.shown = in_use.clone();
    }

    pub fn ready(
        &mut self,
        loaded: &HashSet<String>,
        in_use: &HashSet<String>,
        now: Millis,
        delay: Option<Millis>,
    ) -> Vec<String> {
        let Some(delay) = delay else {
            self.idle_since.clear();
            self.shown.clear();
            return Vec::new();
        };
        self.note_shown(in_use, now);
        self.idle_since
            .retain(|profile, _| loaded.contains(profile));
        let mut due: Vec<String> = Vec::new();
        for profile in loaded {
            if in_use.contains(profile) {
                continue;
            }
            let since = *self.idle_since.entry(profile.clone()).or_insert(now);
            if now - since >= delay {
                due.push(profile.clone());
            }
        }
        due.sort();
        due
    }

    pub fn due(&self, profile: &str, now: Millis, delay: Option<Millis>) -> bool {
        let Some(delay) = delay else {
            return false;
        };
        !self.shown.contains(profile)
            && self
                .idle_since
                .get(profile)
                .is_some_and(|since| now - since >= delay)
    }
}

#[derive(Debug, Default)]
pub struct ProfileUnloading {
    pub idle: IdleProfiles,
    pub unloaded: HashSet<String>,
    pub had_pages: HashSet<String>,
    pub orphaned: HashMap<String, EngineProfileId>,
    pub(crate) pending_deletes: HashMap<String, crate::counted::Counted<EngineProfileId>>,
    pub last_check_at: Option<Millis>,
    pub last_release_at: Option<Millis>,
    pub eager_loaded: bool,
    pub reopened_at: HashMap<String, Instant>,
    pub kept_for_cli: HashSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnloadOutcome {
    Unloaded,
    Busy(String),
    Settling,
}

#[cfg(unix)]
fn same_dir_identity(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(meta_a), Ok(meta_b)) = (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b))
    else {
        return false;
    };
    meta_a.dev() == meta_b.dev() && meta_a.ino() == meta_b.ino()
}

#[cfg(not(unix))]
fn same_dir_identity(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn live_profile_folders(state: &BrowserState) -> Vec<String> {
    let mut folders: Vec<String> = state
        .profiles
        .keys()
        .map(|profile| crate::reconcile::canonical_profile_folder(state, profile))
        .collect();
    folders.push("Default".to_owned());
    folders
}

fn matches_live_folder(
    folder: &str,
    user_data_dir: Option<&std::path::Path>,
    live: &[String],
) -> bool {
    if !unloadable(folder)
        || folder.eq_ignore_ascii_case("Default")
        || live.iter().any(|other| other.eq_ignore_ascii_case(folder))
    {
        return true;
    }
    let Some(user_data_dir) = user_data_dir else {
        return false;
    };
    let target = user_data_dir.join(folder);
    live.iter()
        .any(|other| same_dir_identity(&target, &user_data_dir.join(other)))
}

pub fn existing_orphaned_profile_folders(
    state: &BrowserState,
    user_data_dir: &std::path::Path,
) -> Vec<String> {
    let live = live_profile_folders(state);
    orphaned_profile_candidates(state)
        .into_iter()
        .filter(|folder| {
            std::fs::symlink_metadata(user_data_dir.join(folder)).is_ok_and(|meta| meta.is_dir())
                && !matches_live_folder(folder, Some(user_data_dir), &live)
        })
        .collect()
}

fn orphaned_profile_candidates(state: &BrowserState) -> Vec<String> {
    if state.persisted.orphaned_profile_data.is_empty() {
        return Vec::new();
    }
    let live = live_profile_folders(state);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for raw in &state.persisted.orphaned_profile_data {
        if raw.contains('/') || raw.contains('\\') || raw == "." || raw == ".." {
            continue;
        }
        let folder = crate::reconcile::chromium_profile_folder(raw);
        if !folder.contains('/')
            && !folder.contains('\\')
            && !matches_live_folder(&folder, None, &live)
            && seen.insert(folder.to_ascii_lowercase())
        {
            candidates.push(folder);
        }
    }
    candidates
}

impl AppCoordinator {
    fn engine_ids_of(
        &self,
        state: &BrowserState,
        folder: &str,
    ) -> Vec<(ProfileId, EngineProfileId)> {
        let folder = crate::reconcile::chromium_profile_folder(folder);
        state
            .profiles
            .keys()
            .filter(|profile| crate::reconcile::canonical_profile_folder(state, profile) == folder)
            .filter_map(|profile| self.engine_profile(profile).map(|id| (profile.clone(), id)))
            .collect()
    }

    fn loaded_engine_profiles(&self, state: &BrowserState) -> HashSet<String> {
        state
            .profiles
            .keys()
            .filter(|profile| self.engine_profile(profile).is_some())
            .map(|profile| crate::reconcile::canonical_profile_folder(state, profile))
            .collect()
    }

    pub(crate) fn note_tab_had_page(&self, tab: &TabId) {
        let state = self.store().snapshot();
        let Some(profile) = state
            .tab(tab.as_str())
            .map(|listed| listed.profile_id.clone())
        else {
            return;
        };
        if profile.is_incognito() {
            return;
        }
        let folder = crate::reconcile::canonical_profile_folder(&state, &profile);
        let mut bridge = self.bridge.lock();
        bridge.lifecycle.profiles.had_pages.insert(folder.clone());
        bridge.lifecycle.profiles.unloaded.remove(&folder);
    }

    pub(crate) fn load_profiles_eagerly(&self) {
        let state = self.store().snapshot();
        if state.settings.load_profiles_when_opened {
            return;
        }
        {
            let mut bridge = self.bridge.lock();
            if bridge.lifecycle.profiles.eager_loaded {
                return;
            }
            bridge.lifecycle.profiles.eager_loaded = true;
        }
        for profile in state.profiles.keys().filter(|p| !p.is_incognito()) {
            let _ = self.resolve_profile(profile);
        }
    }

    pub(crate) fn note_profiles_in_use(&self, state: &BrowserState, now: Millis) {
        let held = cli_held_engine_profiles(state);
        let mut in_use = shown_engine_profiles(state);
        in_use.extend(held.iter().cloned());
        let mut bridge = self.bridge.lock();
        let book = &mut bridge.lifecycle.profiles;
        book.idle.note_shown(&in_use, now);
        book.kept_for_cli.retain(|folder| held.contains(folder));
    }

    pub(crate) fn tend_profiles(&self, state: &BrowserState, now: Millis) {
        let (check, release) = {
            let mut bridge = self.bridge.lock();
            let book = &mut bridge.lifecycle.profiles;
            let check = book
                .last_check_at
                .is_none_or(|at| now - at >= CHECK_EVERY_MS);
            let release = book
                .last_release_at
                .is_none_or(|at| now - at >= RELEASE_EVERY_MS);
            if check {
                book.last_check_at = Some(now);
            }
            if release {
                book.last_release_at = Some(now);
            }
            (check, release)
        };
        self.note_profiles_in_use(state, now);
        if check {
            self.check_idle_profiles(state, now);
        }
        if release {
            self.release_unused_profiles(state);
        }
    }

    fn check_idle_profiles(&self, state: &BrowserState, now: Millis) {
        let delay = profile_unload_delay(&state.settings);
        if delay.is_none() {
            let mut bridge = self.bridge.lock();
            bridge
                .lifecycle
                .profiles
                .idle
                .ready(&HashSet::new(), &HashSet::new(), now, None);
            return;
        }
        if engine_profile_count(state) < 2 {
            return;
        }
        let loaded: HashSet<String> = self
            .loaded_engine_profiles(state)
            .into_iter()
            .filter(|folder| unloadable(folder))
            .collect();
        let shown = shown_engine_profiles(state);
        let held = cli_held_engine_profiles(state);
        let mut in_use = shown.clone();
        in_use.extend(held.iter().cloned());
        let due = {
            let mut bridge = self.bridge.lock();
            let book = &mut bridge.lifecycle.profiles;
            book.kept_for_cli.retain(|folder| held.contains(folder));
            for folder in &held {
                if loaded.contains(folder)
                    && !shown.contains(folder)
                    && book.kept_for_cli.insert(folder.clone())
                {
                    ardia_telemetry::counts::count("profiles_kept_for_cli");
                }
            }
            book.idle.ready(&loaded, &in_use, now, delay)
        };
        for folder in due {
            self.unload_idle_profile(&folder, now, false);
        }
    }

    fn kept_from_unloading_by(
        &self,
        state: &BrowserState,
        tab: &TabId,
        shown: &HashSet<TabId>,
    ) -> Option<&'static str> {
        let Some(listed) = state.tab(tab.as_str()) else {
            return Some("tab");
        };
        if shown.contains(tab) {
            return Some("visible");
        }
        if listed.live.peek {
            return Some("ownWindow");
        }
        let bridge = self.bridge.lock();
        if bridge.pending_restores.contains_key(tab) || bridge.closing_rows.contains(tab) {
            return Some("moving");
        }
        if bridge
            .media_access
            .get(tab)
            .is_some_and(|access| access.camera || access.microphone || access.screen)
        {
            return Some("capture");
        }
        if bridge.media.book.pip_open.contains(tab) {
            return Some("pictureInPicture");
        }
        if bridge.devtools_open.contains(tab) {
            return Some("devTools");
        }
        None
    }

    pub(crate) fn unload_idle_profile(
        &self,
        folder: &str,
        now: Millis,
        settled: bool,
    ) -> UnloadOutcome {
        let folder = crate::reconcile::chromium_profile_folder(folder);
        let state = self.store().snapshot();
        let delay = profile_unload_delay(&state.settings);
        let in_use = profiles_in_use(&state).contains(&folder);
        let due = self
            .bridge
            .lock()
            .lifecycle
            .profiles
            .idle
            .due(&folder, now, delay);
        if !unloadable(&folder) || in_use || !due {
            return UnloadOutcome::Busy("notDue".into());
        }
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return UnloadOutcome::Busy("profile".into());
        };
        let ids = self.engine_ids_of(&state, &folder);
        let Some(&(_, engine_profile)) = ids.first() else {
            return UnloadOutcome::Unloaded;
        };
        if self.hidden_profile_busy(engine_profile) {
            self.release_hidden_of_profile(engine_profile);
            return UnloadOutcome::Busy("hidden".into());
        }
        let profiles: HashSet<ProfileId> = state
            .profiles
            .keys()
            .filter(|profile| crate::reconcile::canonical_profile_folder(&state, profile) == folder)
            .cloned()
            .collect();
        {
            let bridge = self.bridge.lock();
            if bridge
                .profile_waits
                .keys()
                .any(|waiting| profiles.contains(waiting))
            {
                return UnloadOutcome::Busy("loading".into());
            }
            if bridge.blocker.is_busy(engine_profile) {
                return UnloadOutcome::Busy("blocker".into());
            }
        }
        let shown: HashSet<TabId> = crate::tab_lifecycle::shown_everywhere(&state);
        let hosted: Vec<(TabId, EngineTabId)> = self
            .bridge
            .lock()
            .tabs
            .iter()
            .filter(|(tab, _)| {
                state
                    .tab(tab.as_str())
                    .is_some_and(|listed| profiles.contains(&listed.profile_id))
            })
            .map(|(tab, engine_tab)| (tab.clone(), *engine_tab))
            .collect();
        for (tab, _) in &hosted {
            if let Some(held_by) = self.kept_from_unloading_by(&state, tab, &shown) {
                return UnloadOutcome::Busy(held_by.into());
            }
        }
        let engine_tabs: Vec<EngineTabId> = hosted.iter().map(|(_, tab)| *tab).collect();
        match engine.sleep_idle_profile(engine_profile, &engine_tabs) {
            Ok(Some(held_by)) if held_by == "sleeping" && !settled => {
                self.later_under(
                    "ardia-profile-unload",
                    crate::counted::token(),
                    SETTLE,
                    move |coordinator| {
                        if !coordinator.is_shutting_down() {
                            let _ = coordinator.unload_idle_profile(
                                &folder,
                                ardia_state::store::now_ms(),
                                true,
                            );
                        }
                    },
                );
                return UnloadOutcome::Settling;
            }
            Ok(Some(held_by)) => return UnloadOutcome::Busy(held_by),
            Ok(None) => {}
            Err(problem) => return UnloadOutcome::Busy(problem.to_string()),
        }
        let mut unloaded_tabs: Vec<TabId> = Vec::new();
        for (tab, engine_tab) in &hosted {
            self.bridge.lock().closing_tabs.insert(*engine_tab);
            let done = engine
                .tab_action(*engine_tab, TabAction::UnloadKeepingHistory)
                .unwrap_or(false);
            if !done {
                self.bridge.lock().closing_tabs.remove(engine_tab);
                self.apply_profile_unload(&unloaded_tabs);
                return UnloadOutcome::Busy("history".into());
            }
            self.unbind_tab(tab);
            self.bridge.lock().lifecycle.history_bound.remove(tab);
            unloaded_tabs.push(tab.clone());
        }
        self.close_blocker_for_profile(engine_profile);
        let status = engine
            .unload_idle_profile(engine_profile)
            .unwrap_or_else(|_| "busy".into());
        self.apply_profile_unload(&unloaded_tabs);
        if status == "busy" {
            return UnloadOutcome::Busy("engine".into());
        }
        self.forget_engine_profile(engine_profile);
        for (profile, other_id) in &ids {
            if *other_id != engine_profile {
                self.forget_profile_binding(profile);
            }
        }
        self.bridge
            .lock()
            .lifecycle
            .profiles
            .unloaded
            .insert(folder);
        ardia_telemetry::counts::count("profiles_unloaded");
        log::info!("an idle profile was unloaded to save memory");
        UnloadOutcome::Unloaded
    }

    pub(crate) fn note_profile_reopening(&self, folder: &str) {
        let folder = crate::reconcile::chromium_profile_folder(folder);
        let reopened = {
            let mut bridge = self.bridge.lock();
            let book = &mut bridge.lifecycle.profiles;
            let reopened = book.unloaded.remove(&folder);
            if reopened {
                book.reopened_at.insert(folder, Instant::now());
            }
            reopened
        };
        if reopened {
            ardia_telemetry::counts::count("unloaded_profiles_reopened");
        }
    }

    pub(crate) fn note_profile_reloaded(&self, profile: &ProfileId) {
        let folder = crate::reconcile::canonical_profile_folder(&self.store().snapshot(), profile);
        let reopened = self
            .bridge
            .lock()
            .lifecycle
            .profiles
            .reopened_at
            .remove(&folder);
        if let Some(at) = reopened {
            let ms = u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX);
            ardia_telemetry::counts::add("unloaded_profile_reload_ms", ms);
        }
    }

    fn apply_profile_unload(&self, tabs: &[TabId]) {
        if !tabs.is_empty() {
            self.dispatch_quietly(ardia_state::actions::Action::ForgetPages {
                tabs: tabs.to_vec(),
            });
        }
        self.mark_dirty();
    }

    pub(crate) fn delete_engine_profile(&self, engine_profile: EngineProfileId) {
        self.close_blocker_for_profile(engine_profile);
        if let Some(engine) = self.engine() {
            let reply = engine.delete_profile(engine_profile);
            let consent = crate::counted::token();
            self.spawn(async move {
                let result = reply.await;
                let removed = matches!(result, Ok(true));
                ardia_telemetry::counts::add_for(
                    consent.as_ref(),
                    if removed {
                        "profile_data_removed"
                    } else {
                        "profile_data_left"
                    },
                    1,
                );
                if let Err(problem) = result {
                    log::warn!("the engine kept a deleted profile's data: {problem}");
                }
            });
        }
    }

    pub(crate) fn clean_orphaned_profile_data_at_launch(&self) {
        let state = self.store().snapshot();
        let candidates = orphaned_profile_candidates(&state);
        if candidates.is_empty() {
            return;
        }
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return;
        };
        let Some(user_data_dir) = engine
            .default_profile()
            .ok()
            .and_then(|id| engine.profile_info(id).ok())
            .and_then(|info| {
                std::path::Path::new(&info.path)
                    .parent()
                    .filter(|dir| dir.is_absolute())
                    .map(std::path::Path::to_path_buf)
            })
        else {
            return;
        };
        let live = live_profile_folders(&state);
        let me = self.weak();
        let started = crate::counted::thread_under(
            "orphaned-profile-scan",
            crate::counted::token(),
            move || {
                let existing: Vec<String> = candidates
                    .into_iter()
                    .filter(|folder| {
                        std::fs::symlink_metadata(user_data_dir.join(folder))
                            .is_ok_and(|meta| meta.is_dir())
                            && !matches_live_folder(folder, Some(&user_data_dir), &live)
                    })
                    .collect();
                if !existing.is_empty()
                    && let Some(coordinator) = me.upgrade()
                {
                    coordinator.post(move |coordinator| {
                        coordinator.delete_orphaned_profile_folders(existing);
                    });
                }
            },
        );
        if let Err(problem) = started {
            log::warn!("abandoned profile folders weren't scanned at launch: {problem}");
        }
    }

    pub fn delete_orphaned_profile_folders(&self, folders: Vec<String>) {
        if self.is_shutting_down() || folders.is_empty() {
            return;
        }
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return;
        };
        let user_data_dir = engine
            .default_profile()
            .ok()
            .and_then(|id| engine.profile_info(id).ok())
            .and_then(|info| {
                std::path::Path::new(&info.path)
                    .parent()
                    .filter(|dir| dir.is_absolute())
                    .map(std::path::Path::to_path_buf)
            });
        let state = self.store().snapshot();
        let live = live_profile_folders(&state);
        for folder in folders {
            if matches_live_folder(&folder, user_data_dir.as_deref(), &live) {
                continue;
            }
            let reply = engine.load_profile(&folder);
            let me = self.weak();
            let user_data_dir = user_data_dir.clone();
            self.spawn(async move {
                let Ok(engine_profile) = reply.await else {
                    return;
                };
                let Some(me) = me.upgrade() else {
                    return;
                };
                if me.is_shutting_down() {
                    return;
                }
                let Some(engine) = me.engine().filter(|engine| engine.is_started()) else {
                    return;
                };
                if engine.default_profile().ok() == Some(engine_profile) {
                    return;
                }
                if me
                    .bridge
                    .lock()
                    .profiles
                    .iter()
                    .any(|(_, id)| id == engine_profile)
                {
                    return;
                }
                let state = me.store().snapshot();
                let live = live_profile_folders(&state);
                if matches_live_folder(&folder, user_data_dir.as_deref(), &live) {
                    return;
                }
                if let (Ok(info), Some(root)) = (
                    engine.profile_info(engine_profile),
                    user_data_dir.as_deref(),
                ) {
                    let loaded_path = std::path::Path::new(&info.path);
                    if live
                        .iter()
                        .any(|other| same_dir_identity(loaded_path, &root.join(other)))
                    {
                        return;
                    }
                }
                if !me.hidden_profile_busy(engine_profile) {
                    me.delete_engine_profile(engine_profile);
                }
            });
        }
    }

    pub(crate) fn release_unused_profiles(&self, state: &BrowserState) {
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return;
        };
        let pending_deletes: Vec<(String, EngineProfileId)> = self
            .bridge
            .lock()
            .lifecycle
            .profiles
            .pending_deletes
            .iter()
            .map(|(folder, id)| (folder.clone(), *id.get()))
            .collect();
        let live_folders = live_profile_folders(state);
        let user_data_dir = engine
            .default_profile()
            .ok()
            .and_then(|id| engine.profile_info(id).ok())
            .and_then(|info| {
                std::path::Path::new(&info.path)
                    .parent()
                    .filter(|dir| dir.is_absolute())
                    .map(std::path::Path::to_path_buf)
            });
        for (folder, engine_profile) in pending_deletes {
            let reused = matches_live_folder(&folder, user_data_dir.as_deref(), &live_folders)
                || self
                    .bridge
                    .lock()
                    .profiles
                    .iter()
                    .any(|(_, id)| id == engine_profile)
                || engine
                    .profile_info(engine_profile)
                    .ok()
                    .zip(user_data_dir.as_deref())
                    .is_some_and(|(info, root)| {
                        let loaded_path = std::path::Path::new(&info.path);
                        live_folders
                            .iter()
                            .any(|other| same_dir_identity(loaded_path, &root.join(other)))
                    });
            if reused {
                self.bridge
                    .lock()
                    .lifecycle
                    .profiles
                    .pending_deletes
                    .remove(&folder);
                continue;
            }
            if !self.bridge.lock().blocker.is_busy(engine_profile) {
                self.close_blocker_for_profile(engine_profile);
            }
            if self.bridge.lock().blocker.is_busy(engine_profile)
                || self.hidden_profile_busy(engine_profile)
            {
                if self.hidden_profile_busy(engine_profile) {
                    self.release_hidden_of_profile(engine_profile);
                }
                continue;
            }
            let queued = {
                let mut bridge = self.bridge.lock();
                bridge.lifecycle.profiles.had_pages.remove(&folder);
                bridge.lifecycle.profiles.pending_deletes.remove(&folder)
            };
            if let Some(queued) = queued {
                queued.run(|engine_profile| self.delete_engine_profile(engine_profile));
            }
        }
        let mut in_use: HashSet<String> = shown_engine_profiles(state);
        in_use.extend(cli_held_engine_profiles(state));
        {
            let bridge = self.bridge.lock();
            in_use.extend(bridge.lifecycle.profiles.pending_deletes.keys().cloned());
            for (tab, _) in bridge.tabs.iter() {
                if let Some(listed) = state.tab(tab.as_str()) {
                    in_use.insert(crate::reconcile::canonical_profile_folder(
                        state,
                        &listed.profile_id,
                    ));
                }
            }
            for waiting in bridge.profile_waits.keys() {
                if state.profiles.contains_key(waiting) {
                    in_use.insert(crate::reconcile::canonical_profile_folder(state, waiting));
                }
            }
        }
        let hidden_busy: HashSet<String> = state
            .profiles
            .keys()
            .filter(|profile| {
                self.engine_profile(profile)
                    .is_some_and(|engine_profile| self.hidden_profile_busy(engine_profile))
            })
            .map(|profile| crate::reconcile::canonical_profile_folder(state, profile))
            .collect();
        in_use.extend(hidden_busy);
        let releasing: Vec<String> = {
            let bridge = self.bridge.lock();
            bridge
                .lifecycle
                .profiles
                .had_pages
                .iter()
                .filter(|folder| unloadable(folder) && !in_use.contains(*folder))
                .cloned()
                .collect()
        };
        for folder in releasing {
            let mut unique: Vec<EngineProfileId> = Vec::new();
            for (_, engine_profile) in self.engine_ids_of(state, &folder) {
                if !unique.contains(&engine_profile) {
                    unique.push(engine_profile);
                }
            }
            if let Some(orphaned) = self
                .bridge
                .lock()
                .lifecycle
                .profiles
                .orphaned
                .get(&folder)
                .copied()
                && !unique.contains(&orphaned)
            {
                unique.push(orphaned);
            }
            let pending_links: Vec<EngineTabId> =
                self.bridge.lock().pending_links.keys().copied().collect();
            let mut all_released = true;
            for engine_profile in unique {
                let has_pending_link = pending_links.iter().any(|tab| {
                    engine.tab_info(*tab).ok().and_then(|info| info.profile) == Some(engine_profile)
                });
                if self.bridge.lock().blocker.is_busy(engine_profile)
                    || has_pending_link
                    || self.hidden_profile_busy(engine_profile)
                {
                    all_released = false;
                    continue;
                }
                self.close_blocker_for_profile(engine_profile);
                match engine.release_profile(engine_profile) {
                    Ok(()) => {
                        self.forget_engine_profile(engine_profile);
                    }
                    Err(problem) if problem.is_gone() => {
                        self.forget_engine_profile(engine_profile);
                    }
                    Err(problem) => {
                        all_released = false;
                        log::debug!("{engine_profile} stayed loaded: {problem}");
                    }
                }
            }
            if all_released {
                self.bridge
                    .lock()
                    .lifecycle
                    .profiles
                    .had_pages
                    .remove(&folder);
            }
        }
    }

    pub(crate) fn release_abandoned_engine_profile(
        &self,
        folder: &str,
        engine_profile: EngineProfileId,
        engine: Option<&dyn ardia_engine::BrowserEngine>,
    ) {
        if !unloadable(folder) {
            return;
        }
        let Some(engine) = engine else {
            let mut bridge = self.bridge.lock();
            bridge
                .lifecycle
                .profiles
                .orphaned
                .insert(folder.to_owned(), engine_profile);
            bridge
                .lifecycle
                .profiles
                .had_pages
                .insert(folder.to_owned());
            return;
        };
        let pending_links: Vec<EngineTabId> =
            self.bridge.lock().pending_links.keys().copied().collect();
        let has_pending_link = pending_links.iter().any(|tab| {
            engine.tab_info(*tab).ok().and_then(|info| info.profile) == Some(engine_profile)
        });
        let hidden_busy = self.hidden_profile_busy(engine_profile);
        if self.bridge.lock().blocker.is_busy(engine_profile) || has_pending_link || hidden_busy {
            if hidden_busy {
                self.release_hidden_of_profile(engine_profile);
            }
            let mut bridge = self.bridge.lock();
            bridge
                .lifecycle
                .profiles
                .orphaned
                .insert(folder.to_owned(), engine_profile);
            bridge
                .lifecycle
                .profiles
                .had_pages
                .insert(folder.to_owned());
            return;
        }
        self.close_blocker_for_profile(engine_profile);
        match engine.release_profile(engine_profile) {
            Ok(()) => {
                self.forget_engine_profile(engine_profile);
                self.bridge
                    .lock()
                    .lifecycle
                    .profiles
                    .had_pages
                    .remove(folder);
            }
            Err(problem) if problem.is_gone() => {
                self.forget_engine_profile(engine_profile);
                self.bridge
                    .lock()
                    .lifecycle
                    .profiles
                    .had_pages
                    .remove(folder);
            }
            Err(problem) => {
                log::debug!("{engine_profile} stayed loaded: {problem}");
                let mut bridge = self.bridge.lock();
                bridge
                    .lifecycle
                    .profiles
                    .orphaned
                    .insert(folder.to_owned(), engine_profile);
                bridge
                    .lifecycle
                    .profiles
                    .had_pages
                    .insert(folder.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::settings::UnloadProfilesAfter;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn an_idle_profile_unloaded_and_opened_again_is_counted_with_its_reload_time() {
        use ardia_state::actions::Action;
        let started = crate::telemetry::test_client::start(true);
        let consent = ardia_telemetry::consent_now();
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let work = app
            .dispatch_quietly(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .and_then(|outcome| outcome.profile)
            .expect("a profile");
        app.dispatch_quietly(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("memorySaver", true)
                .set("unloadProfilesAfter", "5m"),
            from_sync: false,
        });
        world.pump();
        let delay = 5 * 60_000;
        let folder = app.store().snapshot().engine_profile(&work);
        let unload_at = |at: Millis| {
            assert!(app.resolve_profile(&work).is_some(), "work is loaded");
            app.bridge.lock().extension_watched.insert(work.clone());
            app.check_idle_profiles(&app.store().snapshot(), at);
            app.check_idle_profiles(&app.store().snapshot(), at + delay);
            assert!(app.engine_profile(&work).is_none(), "work was unloaded");
            assert!(!app.bridge.lock().extension_watched.contains(&work));
        };
        let taken = || ardia_telemetry::counts::take(consent.as_ref());
        let field = |counts: &serde_json::Map<String, serde_json::Value>, name: &str| {
            counts
                .get(name)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        taken();
        unload_at(1_000_000);
        assert_eq!(field(&taken(), "profiles_unloaded"), 1);
        assert!(app.resolve_profile(&work).is_some());
        world.pump();
        let counts = taken();
        assert_eq!(field(&counts, "unloaded_profiles_reopened"), 1);
        assert!(
            app.bridge.lock().lifecycle.profiles.reopened_at.is_empty(),
            "the reload closes the reopening"
        );
        assert!(
            app.resolve_profile(&work).is_some(),
            "a loaded profile isn't reopened"
        );
        assert_eq!(field(&taken(), "unloaded_profiles_reopened"), 0);

        unload_at(2_000_000);
        app.note_profile_reopening(&folder);
        std::thread::sleep(Duration::from_millis(20));
        let id = app.engine_profile(&work);
        assert!(id.is_none());
        assert!(app.resolve_profile(&work).is_some());
        world.pump();
        let counts = taken();
        assert_eq!(field(&counts, "profiles_unloaded"), 1);
        assert_eq!(field(&counts, "unloaded_profiles_reopened"), 1);
        assert!(field(&counts, "unloaded_profile_reload_ms") >= 20);
        drop(started);
    }

    #[test]
    fn a_profile_holding_cli_tabs_stays_loaded_and_is_counted_once() {
        use ardia_state::actions::Action;
        let _serial = crate::control_tabs::HOLD_TESTS.lock();
        let _scope = crate::control_scope::ControlScope::isolated();
        crate::control_tabs::release_all_holds();
        let started = crate::telemetry::test_client::start(true);
        let consent = ardia_telemetry::consent_now();
        let world = crate::tab_lifecycle::tests::World::new(1);
        let app = &world.app;
        let work = app
            .dispatch_quietly(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .and_then(|outcome| outcome.profile)
            .expect("a profile");
        app.dispatch_quietly(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("memorySaver", true)
                .set("unloadProfilesAfter", "5m"),
            from_sync: false,
        });
        let tab = world.hidden[0].clone();
        app.dispatch_quietly(Action::MoveTabsToProfile {
            tabs: vec![tab.clone()],
            profile: work.clone(),
            before: None,
            background: true,
        });
        world.pump();
        let state = app.store().snapshot();
        assert_eq!(state.tab(tab.as_str()).map(|t| &t.profile_id), Some(&work));
        let folder = crate::reconcile::canonical_profile_folder(&state, &work);
        assert!(!shown_engine_profiles(&state).contains(&folder));
        assert!(app.resolve_profile(&work).is_some(), "work is loaded");
        crate::control_tabs::hold_tabs_for_tests("agent", vec![tab.clone()]);
        assert!(cli_held_engine_profiles(&state).contains(&folder));
        let delay = 5 * 60_000;
        let kept = || {
            ardia_telemetry::counts::take(consent.as_ref())
                .get("profiles_kept_for_cli")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        let due = |at: Millis| {
            app.bridge
                .lock()
                .lifecycle
                .profiles
                .idle
                .due(&folder, at, Some(delay))
        };
        kept();
        app.check_idle_profiles(&state, 1_000_000);
        app.check_idle_profiles(&state, 1_000_000 + delay);
        assert!(!due(1_000_000 + delay), "a held profile isn't idle");
        assert!(app.engine_profile(&work).is_some(), "work stays loaded");
        assert_eq!(
            app.unload_idle_profile(&folder, 1_000_000 + delay, false),
            UnloadOutcome::Busy("notDue".into())
        );
        assert_eq!(kept(), 1);
        app.check_idle_profiles(&state, 1_000_000 + 2 * delay);
        assert_eq!(kept(), 0, "counted once per hold");
        crate::control_tabs::release_all_holds();
        app.tend_profiles(&state, 1_000_000 + 3 * delay);
        assert!(app.bridge.lock().lifecycle.profiles.kept_for_cli.is_empty());
        assert!(due(1_000_000 + 4 * delay), "idle once the hold ends");
        crate::control_tabs::hold_tabs_for_tests("agent", vec![tab]);
        app.check_idle_profiles(&state, 1_000_000 + 4 * delay);
        assert_eq!(kept(), 1, "a new hold counts again");
        crate::control_tabs::release_all_holds();
        drop(started);
    }

    fn unload_world() -> (
        crate::tab_lifecycle::tests::World,
        ProfileId,
        EngineProfileId,
        ardia_engine::EngineWindowId,
    ) {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        let world = crate::tab_lifecycle::tests::World::new(1);
        let work = world
            .app
            .dispatch_quietly(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .and_then(|outcome| outcome.profile)
            .expect("a profile");
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("memorySaver", true)
                .set("unloadProfilesAfter", "5m"),
            from_sync: false,
        });
        world.pump();
        assert!(world.app.resolve_profile(&work).is_some());
        let engine_profile = world.app.engine_profile(&work).expect("an engine profile");
        let engine = world.engine.clone();
        let hidden = world
            .app
            .hidden_window(
                engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || {
                    engine
                        .create_window(ardia_engine::Rect::new(0.0, 0.0, 640.0, 400.0))
                        .ok()
                },
                |_| true,
            )
            .expect("a hidden window");
        (world, work, engine_profile, hidden)
    }

    #[test]
    fn a_profile_with_an_empty_hidden_window_closes_it_and_unloads_once_it_is_gone() {
        use ardia_engine::BrowserEngine;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        world.engine.hold_window_closes(hidden, true);
        let state = world.app.store().snapshot();
        let folder = state.engine_profile(&work);
        let delay = 5 * 60_000;
        world.app.check_idle_profiles(&state, 1_000_000);
        assert_eq!(
            world
                .app
                .unload_idle_profile(&folder, 1_000_000 + delay, true),
            UnloadOutcome::Busy("hidden".into())
        );
        assert_eq!(
            world.app.hidden_state(hidden),
            Some(crate::hidden_windows::State::Closing),
            "the engine held the close back"
        );
        assert_eq!(
            world
                .app
                .unload_idle_profile(&folder, 1_000_000 + delay, true),
            UnloadOutcome::Busy("hidden".into()),
            "a window that is still closing keeps the profile"
        );
        world.engine.hold_window_closes(hidden, false);
        world.app.tick_hidden_windows_at(
            std::time::Instant::now() + crate::hidden_windows::LONGEST_RETRY,
        );
        world.pump();
        assert_eq!(
            world.app.hidden_state(hidden),
            None,
            "asked again, it closed and its WindowClosed ended it"
        );
        assert_eq!(
            world
                .app
                .unload_idle_profile(&folder, 1_000_000 + delay, true),
            UnloadOutcome::Unloaded
        );
        assert!(
            world.engine.profile_info(engine_profile).is_err(),
            "the profile is released"
        );
    }

    #[test]
    fn a_profile_whose_hidden_window_is_being_moved_into_stays_loaded() {
        use ardia_state::actions::Action;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, engine_profile, hidden) = unload_world();
        let tab = world.hidden[0].clone();
        world.app.dispatch_quietly(Action::MoveTabsToProfile {
            tabs: vec![tab.clone()],
            profile: work.clone(),
            before: None,
            background: true,
        });
        world.pump();
        assert!(
            world.app.engine_tab(&tab).is_some(),
            "the work tab has a page"
        );
        let held = world
            .app
            .reserve_hidden(
                engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing window");
        assert_eq!(held.window, hidden);
        let state = world.app.store().snapshot();
        let folder = state.engine_profile(&work);
        let delay = 5 * 60_000;
        world.app.check_idle_profiles(&state, 1_000_000);
        assert_eq!(
            world
                .app
                .unload_idle_profile(&folder, 1_000_000 + delay, true),
            UnloadOutcome::Busy("hidden".into())
        );
        assert_eq!(
            world.app.hidden_state(hidden),
            Some(crate::hidden_windows::State::Reserved(1)),
            "the window a request holds stays"
        );
        assert!(
            world.app.engine_tab(&tab).is_some(),
            "the profile's tabs keep their pages while a request holds its hidden window"
        );
        drop(held);
    }

    #[test]
    fn periodic_release_keeps_a_profile_alive_while_a_hidden_window_owns_it() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        let tab = world.hidden[0].clone();
        world.app.dispatch_quietly(Action::MoveTabsToProfile {
            tabs: vec![tab.clone()],
            profile: work.clone(),
            before: None,
            background: true,
        });
        world.pump();
        assert!(world.app.engine_tab(&tab).is_some());
        world.app.dispatch_quietly(Action::CloseTabs {
            tabs: vec![tab],
            last_closes_window: false,
        });
        world.pump();

        let held = world
            .app
            .reserve_hidden(
                engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing hidden window");
        assert_eq!(held.window, hidden);
        world
            .app
            .release_unused_profiles(&world.app.store().snapshot());
        assert_eq!(
            world.app.engine_profile(&work),
            Some(engine_profile),
            "reserved hidden window keeps the normal space profile bound"
        );
        assert!(
            world.engine.profile_info(engine_profile).is_ok(),
            "reserved hidden window keeps the engine profile alive"
        );

        world.engine.hold_window_closes(hidden, true);
        drop(held);
        world.app.close_hidden(hidden);
        assert_eq!(
            world.app.hidden_state(hidden),
            Some(crate::hidden_windows::State::Closing)
        );
        world
            .app
            .release_unused_profiles(&world.app.store().snapshot());
        assert_eq!(
            world.app.engine_profile(&work),
            Some(engine_profile),
            "a hidden window awaiting close confirmation still keeps the profile bound"
        );
        assert!(
            world.engine.profile_info(engine_profile).is_ok(),
            "a hidden window awaiting close confirmation still keeps the engine profile alive"
        );

        world.engine.hold_window_closes(hidden, false);
        world.app.tick_hidden_windows_at(
            std::time::Instant::now() + crate::hidden_windows::LONGEST_RETRY,
        );
        world.pump();
        assert_eq!(world.app.hidden_state(hidden), None);
        assert_eq!(
            world.app.engine_profile(&work),
            None,
            "once the hidden window closes, the unused profile releases cleanly"
        );
        assert!(world.engine.profile_info(engine_profile).is_err());
    }

    #[test]
    fn orphaned_engine_profile_waits_for_hidden_window_before_releasing() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, old_engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        let personal = ProfileId::default_profile();
        let held = world
            .app
            .reserve_hidden(
                old_engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing hidden window");
        assert_eq!(held.window, hidden);

        world.app.dispatch_quietly(Action::ShareProfileData {
            profile: work,
            with: personal,
        });
        world.pump();
        assert!(
            world.engine.profile_info(old_engine_profile).is_ok(),
            "abandoning a profile must not release it while a hidden window still owns it"
        );

        world
            .app
            .release_unused_profiles(&world.app.store().snapshot());
        assert!(
            world.engine.profile_info(old_engine_profile).is_ok(),
            "periodic release must not drop an orphaned profile owned by a hidden window"
        );

        drop(held);
        world.app.close_hidden(hidden);
        world.app.tick_hidden_windows_at(
            std::time::Instant::now() + crate::hidden_windows::LONGEST_RETRY,
        );
        world.pump();
        assert_eq!(world.app.hidden_state(hidden), None);
        assert!(
            world.engine.profile_info(old_engine_profile).is_err(),
            "once the hidden window closes, the orphaned profile releases"
        );
    }

    #[test]
    fn deleting_last_sharing_space_waits_for_hidden_window_before_deleting_profile() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, old_engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        let personal = ProfileId::default_profile();
        let side = world
            .app
            .dispatch_quietly(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .and_then(|outcome| outcome.profile)
            .expect("side profile");
        world.app.dispatch_quietly(Action::ShareProfileData {
            profile: side.clone(),
            with: work.clone(),
        });
        world.pump();

        let held = world
            .app
            .reserve_hidden(
                old_engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing hidden window");
        assert_eq!(held.window, hidden);

        world.app.dispatch_quietly(Action::ShareProfileData {
            profile: work,
            with: personal,
        });
        world.pump();

        world
            .app
            .dispatch_quietly(Action::DeleteProfile { profile: side });
        world.pump();
        assert!(
            world.engine.profile_info(old_engine_profile).is_ok(),
            "deleting the last space must not invalidate a profile while a hidden window still owns it"
        );
        assert!(
            world
                .app
                .bridge
                .lock()
                .lifecycle
                .profiles
                .pending_deletes
                .values()
                .any(|id| *id.get() == old_engine_profile),
            "deferred delete should track the profile until the hidden window closes"
        );

        world
            .app
            .release_unused_profiles(&world.app.store().snapshot());
        assert!(
            world.engine.profile_info(old_engine_profile).is_ok(),
            "periodic release must keep a pending-delete profile alive while the hidden window is open"
        );

        drop(held);
        world.app.close_hidden(hidden);
        world.app.tick_hidden_windows_at(
            std::time::Instant::now() + crate::hidden_windows::LONGEST_RETRY,
        );
        world.pump();
        assert_eq!(world.app.hidden_state(hidden), None);
        assert!(
            world.engine.profile_info(old_engine_profile).is_err(),
            "once the hidden window closes, the pending delete completes"
        );
        assert!(
            world
                .app
                .bridge
                .lock()
                .lifecycle
                .profiles
                .pending_deletes
                .is_empty()
        );
    }

    #[test]
    fn orphaned_profile_folders_from_previous_session_are_cleaned_on_launch() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        let work_folder =
            crate::reconcile::canonical_profile_folder(&world.app.store().snapshot(), &work);
        let held = world
            .app
            .reserve_hidden(
                engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing hidden window");
        assert_eq!(held.window, hidden);

        world
            .app
            .dispatch_quietly(Action::DeleteProfile { profile: work });
        world.pump();
        assert!(world.engine.profile_info(engine_profile).is_ok());

        let snapshot = world.app.store().snapshot();
        let user_data = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(user_data.path().join(&work_folder)).unwrap();
        std::fs::create_dir_all(user_data.path().join("Default")).unwrap();
        let found = existing_orphaned_profile_folders(&snapshot, user_data.path());
        assert_eq!(
            found,
            vec![work_folder],
            "launch scan must find leftover deleted space folders and ignore Default"
        );

        let fresh_world = crate::tab_lifecycle::tests::World::new(0);
        let reloaded = futures::executor::block_on(fresh_world.engine.load_profile(&found[0]))
            .expect("orphaned profile loaded");
        fresh_world.app.delete_orphaned_profile_folders(found);
        for _ in 0..8 {
            fresh_world.app.poll_parked();
            if fresh_world.app.pump().rounds == 0 && fresh_world.app.poll_parked() == 0 {
                break;
            }
        }
        assert!(
            fresh_world.engine.profile_info(reloaded).is_err(),
            "launch orphan cleanup must delete leftover profile data during normal runtime"
        );

        world.app.begin_shutdown();
        world.pump();
        assert!(
            world.engine.profile_info(engine_profile).is_ok(),
            "shutdown must not invoke engine.delete_profile during PostMainMessageLoopRun"
        );
        drop(held);
    }

    #[test]
    fn case_insensitive_surviving_space_and_alias_delete_protect_shared_data() {
        use ardia_state::actions::Action;
        use ardia_state::profiles::Profile;
        use ardia_theme::ProfileColor;
        let mut state = BrowserState::from_session(
            ardia_state::persistence::session::SessionData::fresh(Default::default()),
            0,
        );
        let lower = ProfileId::new("work");
        let upper = ProfileId::new("Work");
        let prefixed = ProfileId::new("Profile work");
        std::sync::Arc::make_mut(&mut state.profiles).insert(
            upper.clone(),
            std::sync::Arc::new(Profile::new(upper.clone(), "Work", ProfileColor::Blue, 0)),
        );
        std::sync::Arc::make_mut(&mut state.profile_order).push(upper);
        std::sync::Arc::make_mut(&mut state.persisted)
            .orphaned_profile_data
            .push("work".into());
        let user_data = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(user_data.path().join("Profile Work")).unwrap();
        assert!(
            existing_orphaned_profile_folders(&state, user_data.path()).is_empty(),
            "a surviving space matching case-insensitively or by filesystem identity must never be scheduled for deletion"
        );

        let mut alias_state = BrowserState::from_session(
            ardia_state::persistence::session::SessionData::fresh(Default::default()),
            0,
        );
        std::sync::Arc::make_mut(&mut alias_state.profiles).insert(
            lower.clone(),
            std::sync::Arc::new(Profile::new(lower.clone(), "Work", ProfileColor::Blue, 0)),
        );
        std::sync::Arc::make_mut(&mut alias_state.profiles).insert(
            prefixed.clone(),
            std::sync::Arc::new(Profile::new(
                prefixed.clone(),
                "Prefixed",
                ProfileColor::Green,
                0,
            )),
        );
        std::sync::Arc::make_mut(&mut alias_state.profile_order).push(lower.clone());
        std::sync::Arc::make_mut(&mut alias_state.profile_order).push(prefixed.clone());
        let store = ardia_state::BrowserStore::in_memory(
            alias_state,
            ardia_state::ids::IdGen::with_launch("alias-orphan"),
        );
        store
            .dispatch(Action::DeleteProfile { profile: lower })
            .unwrap();
        assert!(
            store.snapshot().persisted.orphaned_profile_data.is_empty(),
            "deleting one alias of a shared canonical folder must not record an orphan deletion marker"
        );
        store
            .dispatch(Action::ShareProfileData {
                profile: prefixed,
                with: ProfileId::default_profile(),
            })
            .unwrap();
        assert!(
            store.snapshot().persisted.orphaned_profile_data.is_empty(),
            "rebinding the surviving alias to Personal must not leave a stale orphan deletion marker"
        );
    }

    #[test]
    fn pending_profile_delete_is_cancelled_if_a_new_space_reuses_the_folder() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        use ardia_state::profiles::Profile;
        use ardia_theme::ProfileColor;
        let _scope = crate::control_scope::ControlScope::isolated();
        let (world, work, engine_profile, hidden) = unload_world();
        world.app.set_hidden_timers(false);
        let work_folder =
            crate::reconcile::canonical_profile_folder(&world.app.store().snapshot(), &work);
        let held = world
            .app
            .reserve_hidden(
                engine_profile,
                crate::hidden_windows::Purpose::Offscreen,
                || None,
                |_| true,
            )
            .expect("the existing hidden window");
        assert_eq!(held.window, hidden);

        world
            .app
            .dispatch_quietly(Action::DeleteProfile { profile: work });
        world.pump();
        assert!(
            world
                .app
                .bridge
                .lock()
                .lifecycle
                .profiles
                .pending_deletes
                .contains_key(&work_folder)
        );

        let mut reused_state = (*world.app.store().snapshot()).clone();
        let synced = ProfileId::new(work_folder);
        std::sync::Arc::make_mut(&mut reused_state.profiles).insert(
            synced.clone(),
            std::sync::Arc::new(Profile::new(
                synced.clone(),
                "Synced",
                ProfileColor::Blue,
                0,
            )),
        );
        std::sync::Arc::make_mut(&mut reused_state.profile_order).push(synced);

        world.app.release_unused_profiles(&reused_state);
        assert!(
            world
                .app
                .bridge
                .lock()
                .lifecycle
                .profiles
                .pending_deletes
                .is_empty(),
            "a queued delete must be cancelled once another space reuses its canonical folder"
        );
        assert!(
            world.engine.profile_info(engine_profile).is_ok(),
            "cancelling the queued delete must keep the reused engine profile alive"
        );
        drop(held);
    }

    #[test]
    fn the_unload_delay_needs_memory_saver() {
        let mut settings = Settings::default();
        assert_eq!(profile_unload_delay(&settings), None);
        settings.unload_profiles_after = UnloadProfilesAfter::FifteenMinutes;
        assert_eq!(profile_unload_delay(&settings), Some(15 * 60_000));
        settings.memory_saver = false;
        assert_eq!(profile_unload_delay(&settings), None);
    }

    #[test]
    fn personal_and_private_profiles_never_unload() {
        assert!(!unloadable(""));
        assert!(!unloadable("private-1@work"));
        assert!(unloadable("work"));
    }

    #[test]
    fn a_profile_unloads_once_it_has_been_idle_for_the_delay() {
        let mut idle = IdleProfiles::default();
        let delay = Some(5 * 60_000);
        let loaded = set(&["work", "play"]);
        assert!(idle.ready(&loaded, &set(&["work"]), 0, delay).is_empty());
        assert!(
            idle.ready(&loaded, &set(&["work"]), 4 * 60_000, delay)
                .is_empty()
        );
        assert_eq!(
            idle.ready(&loaded, &set(&["work"]), 5 * 60_000, delay),
            vec!["play".to_owned()]
        );
        assert!(idle.due("play", 5 * 60_000, delay));
        assert!(!idle.due("work", 5 * 60_000, delay));
        idle.note_shown(&set(&["play"]), 6 * 60_000);
        assert!(!idle.due("play", 20 * 60_000, delay));
        assert!(
            idle.ready(&loaded, &set(&["play"]), 10 * 60_000, delay)
                .is_empty()
        );
        assert_eq!(
            idle.ready(&loaded, &set(&["play"]), 11 * 60_000, delay),
            vec!["work".to_owned()]
        );
        assert!(idle.ready(&loaded, &set(&[]), 11 * 60_000, None).is_empty());
        assert!(!idle.due("work", 11 * 60_000, delay));
    }

    #[test]
    fn releasing_unused_shared_data_profile_keeps_both_spaces_working_for_pins_and_search() {
        use ardia_state::actions::{Action, NewTab};
        use ardia_state::model::TabPin;
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let personal = ProfileId::default_profile();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        let side = app
            .dispatch_action(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("side profile");
        app.dispatch_action(Action::ShareProfileData {
            profile: side.clone(),
            with: work.clone(),
        })
        .unwrap();
        world.pump();

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        })
        .unwrap();
        let work_tab = app
            .dispatch_action(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://work.example/".into()),
                    profile: Some(work.clone()),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(app.engine_tab(&work_tab).is_some());

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: side.clone(),
        })
        .unwrap();
        let pinned = app
            .dispatch_action(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://pinned.example/".into()),
                    profile: Some(side.clone()),
                    pin: Some(TabPin::Row),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(app.engine_tab(&pinned).is_some());

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: personal,
        })
        .unwrap();
        let shared_tabs: Vec<TabId> = app
            .store()
            .snapshot()
            .tabs
            .values()
            .filter(|t| t.profile_id == work || t.profile_id == side)
            .map(|t| t.id.clone())
            .collect();
        app.dispatch_action(Action::CloseTabs {
            tabs: shared_tabs,
            last_closes_window: false,
        })
        .unwrap();
        world.pump();
        assert!(
            app.store().snapshot().tab(pinned.as_str()).is_some(),
            "closing a pinned tab unloads it while keeping the pin in the sidebar"
        );
        assert!(
            app.engine_tab(&pinned).is_none(),
            "pinned tab must be unloaded before releasing the unused shared profile"
        );

        app.tend_profiles(
            &app.store().snapshot(),
            ardia_state::store::now_ms() + RELEASE_EVERY_MS + 1,
        );
        world.pump();
        assert!(
            app.engine_profile(&work).is_none() && app.engine_profile(&side).is_none(),
            "releasing an unused shared folder must forget every space mapped to it"
        );

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: side.clone(),
        })
        .unwrap();
        world.pump();
        app.dispatch_action(Action::ActivateTab {
            tab: pinned.clone(),
        })
        .unwrap();
        world.pump();
        assert!(
            app.engine_tab(&pinned).is_some(),
            "pinned tab in shared space must open after unused profile release"
        );
        assert!(
            app.service_profile_dir(&side).is_some(),
            "shared space must have a service profile dir for search suggestions"
        );
        let search = app
            .dispatch_action(Action::NewTab {
                window,
                tab: NewTab {
                    url: Some("https://www.google.com/search?q=ardia".into()),
                    profile: Some(side),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(
            app.engine_tab(&search).is_some(),
            "search in shared space must open after unused profile release"
        );
    }

    #[test]
    fn unloading_a_shared_profile_reopens_cleanly_and_waits_for_a_loading_sibling() {
        use ardia_state::actions::{Action, NewTab};
        use ardia_state::model::TabPin;
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        let side = app
            .dispatch_action(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("side profile");
        app.dispatch_action(Action::ShareProfileData {
            profile: side.clone(),
            with: work.clone(),
        })
        .unwrap();
        app.dispatch_action(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("memorySaver", true)
                .set("unloadProfilesAfter", "5m"),
            from_sync: false,
        })
        .unwrap();
        world.pump();

        let delay = 5 * 60_000;
        let folder = crate::reconcile::canonical_profile_folder(&app.store().snapshot(), &work);
        assert!(app.resolve_profile(&work).is_some());
        world.pump();
        {
            let mut bridge = app.bridge.lock();
            bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
            let wait_id = bridge.next_profile_wait;
            bridge.profile_waits.insert(side.clone(), wait_id);
        }
        app.check_idle_profiles(&app.store().snapshot(), 1_000_000);
        assert_eq!(
            app.unload_idle_profile(&folder, 1_000_000 + delay, false),
            UnloadOutcome::Busy("loading".into()),
            "a shared folder must not unload while a sibling space is loading it"
        );
        app.bridge.lock().profile_waits.remove(&side);

        assert!(app.resolve_profile(&side).is_some());
        world.pump();
        app.check_idle_profiles(&app.store().snapshot(), 2_000_000);
        app.check_idle_profiles(&app.store().snapshot(), 2_000_000 + delay);
        assert!(app.engine_profile(&work).is_none());
        assert!(app.engine_profile(&side).is_none());

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: side.clone(),
        })
        .unwrap();
        let pinned = app
            .dispatch_action(Action::NewTab {
                window,
                tab: NewTab {
                    url: Some("https://pinned.example/".into()),
                    profile: Some(side),
                    pin: Some(TabPin::Row),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(app.engine_tab(&pinned).is_some());
    }

    #[test]
    fn a_space_recovering_from_failed_profile_loads_opens_pinned_tabs_and_search() {
        use ardia_state::actions::{Action, NewTab};
        use ardia_state::model::TabPin;
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let side = app
            .dispatch_action(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("side profile");
        app.dispatch_action(Action::ShareProfileData {
            profile: side.clone(),
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.pump();

        let folder = app.store().snapshot().engine_profile(&side);
        for _ in 0..4 {
            let wait_id = {
                let mut bridge = app.bridge.lock();
                bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
                let id = bridge.next_profile_wait;
                bridge.profile_waits.insert(side.clone(), id);
                id
            };
            app.profile_ready(
                &side,
                wait_id,
                crate::reconcile::ExpectedProfile::Regular(folder.clone()),
                Err(ardia_engine::EngineError::failed("transient failure")),
            );
        }

        let (stale_wait, newer_wait) = {
            let mut bridge = app.bridge.lock();
            bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
            let stale = bridge.next_profile_wait;
            bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
            let newer = bridge.next_profile_wait;
            bridge.profile_waits.insert(side.clone(), newer);
            (stale, newer)
        };
        app.profile_ready(
            &side,
            stale_wait,
            crate::reconcile::ExpectedProfile::Regular("Profile stale".into()),
            Err(ardia_engine::EngineError::failed("obsolete failure")),
        );
        assert_eq!(
            app.bridge.lock().profile_waits.get(&side),
            Some(&newer_wait),
            "an obsolete completion must not clear a newer load wait"
        );
        app.bridge.lock().profile_waits.remove(&side);

        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: side.clone(),
        })
        .unwrap();
        let pinned = app
            .dispatch_action(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://pinned.example/".into()),
                    profile: Some(side.clone()),
                    pin: Some(TabPin::Row),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(
            app.engine_tab(&pinned).is_some(),
            "pinned tab must open after earlier transient profile load failures"
        );
        let search = app
            .dispatch_action(Action::NewTab {
                window,
                tab: NewTab {
                    url: Some("https://www.google.com/search?q=ardia".into()),
                    profile: Some(side),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .unwrap();
        world.pump();
        assert!(
            app.engine_tab(&search).is_some(),
            "search must open after earlier transient profile load failures"
        );
    }

    #[test]
    fn reloading_and_rebinding_profiles_unwedge_settings_downloads_extensions_and_private_windows()
    {
        use ardia_state::actions::{Action, NewTab};
        use ardia_state::windows::WindowKind;
        use ardia_ui::settings::data::SettingsQuery;
        use serde_json::json;

        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        world
            .engine
            .set_service_handler("ac_downloads_settings", |profile, _| {
                if profile.ends_with("Default") || profile.is_empty() {
                    Ok(json!({ "folder": "/tmp/personal-dl", "askWhereToSave": false }))
                } else {
                    Ok(json!({ "folder": "/tmp/work-dl", "askWhereToSave": true }))
                }
            });
        let window = app.store().snapshot().window_order[0].clone();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        })
        .unwrap();
        let _ = app
            .dispatch_action(Action::NewTab {
                window,
                tab: NewTab {
                    url: Some("https://work.example/".into()),
                    profile: Some(work.clone()),
                    ..NewTab::default()
                },
            })
            .unwrap();
        world.pump();
        let work_engine = app.engine_profile(&work).expect("work loaded");

        let _ = app.cached_download_settings(&work);
        world.pump();
        assert_eq!(
            app.cached_download_settings(&work)
                .map(|settings| settings.folder),
            Some("/tmp/work-dl".into())
        );

        let password_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let password_counter = password_calls.clone();
        world
            .engine
            .set_service_handler("ac_passwords_list", move |_, _| {
                password_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(json!({ "credentials": [] }))
            });
        let query = SettingsQuery::Passwords(work.clone());
        world.engine.gate().hold_services(&["ac_passwords_list"]);
        {
            let mut bridge = app.bridge.lock();
            let _ = bridge.begin_extension_load(&work, false);
            assert!(bridge.extension_loads.contains_key(&work));
        }
        let _ = app.settings_value_of(&query);
        let held_password = world.engine.gate().held().pop().expect("held passwords");
        app.forget_engine_profile(work_engine);
        assert!(
            !app.bridge.lock().extension_loads.contains_key(&work),
            "reloading a profile must clear in-flight extension_loads"
        );
        world.engine.gate().stop_holding();
        world.engine.gate().release(held_password.id);
        world.pump();
        let _ = app.resolve_profile(&work);
        world.pump();
        let before_retry = password_calls.load(std::sync::atomic::Ordering::SeqCst);
        let _ = app.settings_value_of(&query);
        world.pump();
        assert!(
            password_calls.load(std::sync::atomic::Ordering::SeqCst) > before_retry,
            "settings reads must not stay wedged after reloading an engine profile"
        );

        world
            .engine
            .gate()
            .hold_services(&["ac_downloads_settings"]);
        app.bridge.lock().settings_data.forget_profile(&work);
        let _ = app.cached_download_settings(&work);
        let held_download = world.engine.gate().held().pop().expect("held downloads");
        app.dispatch_action(Action::ShareProfileData {
            profile: work.clone(),
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.engine.gate().stop_holding();
        world.engine.gate().release(held_download.id);
        world.pump();
        let _ = app.cached_download_settings(&work);
        world.pump();
        assert_eq!(
            app.cached_download_settings(&work)
                .map(|settings| settings.folder),
            Some("/tmp/personal-dl".into()),
            "sharing data must clear old download settings, drop stale replies, and read the new folder"
        );

        app.bridge.lock().profile_failures.insert(work.clone(), 4);
        let private_window = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Incognito,
                profile: Some(work.clone()),
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .expect("private window");
        assert!(
            !app.bridge.lock().profile_failures.contains_key(&work),
            "opening a private window must clear the original profile failure budget"
        );
        let _ = private_window;
    }

    #[test]
    fn stale_recovery_is_bounded_late_abandoned_loads_release_and_new_tab_cache_clears_on_rebind() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::Action;
        use ardia_state::new_tab_extensions::NewTabCandidate;
        use ardia_state::settings::SettingsPatch;

        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        app.dispatch_action(Action::UpdateSettings {
            patch: SettingsPatch::new().set("newTabOpens", "page"),
            from_sync: false,
        })
        .unwrap();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        })
        .unwrap();
        world.pump();

        app.bridge.lock().new_tab_pages.set_list(
            work.clone(),
            vec![NewTabCandidate {
                id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                enabled: true,
                new_tab_page: Some("index.html".into()),
                new_tab_rank: Some(1.0),
            }],
            ardia_state::store::now_ms(),
        );
        assert_eq!(
            app.new_tab_page_choice(&window).url.as_deref(),
            Some("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/index.html")
        );

        let old_raw = app.store().snapshot().engine_profile(&work);
        let old_folder = crate::reconcile::canonical_profile_folder(&app.store().snapshot(), &work);
        let stale_wait = {
            let mut bridge = app.bridge.lock();
            bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
            bridge.next_profile_wait
        };
        app.dispatch_action(Action::ShareProfileData {
            profile: work.clone(),
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.pump();

        assert_ne!(
            app.new_tab_page_choice(&window).url.as_deref(),
            Some("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/index.html"),
            "rebinding a space must clear cached New Tab extension overrides from the old folder"
        );

        let late_loaded = futures::executor::block_on(world.engine.load_profile(&old_folder))
            .expect("late profile");
        assert!(world.engine.profile_info(late_loaded).is_ok());
        app.profile_ready(
            &work,
            stale_wait,
            crate::reconcile::ExpectedProfile::Regular(old_raw),
            Ok(late_loaded),
        );
        assert!(
            world.engine.profile_info(late_loaded).is_err(),
            "a late load completion for an abandoned folder must release its handle"
        );

        let side = app
            .dispatch_action(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("side profile");
        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: side.clone(),
        })
        .unwrap();
        world.pump();
        for _ in 0..5 {
            let current = app
                .engine_profile(&side)
                .unwrap_or_else(|| world.engine.default_profile().unwrap());
            app.recover_stale_engine_profile(current, &side);
        }
        assert!(
            app.resolve_profile(&side).is_none(),
            "repeated consecutive stale-profile recoveries must stop instead of looping forever"
        );
        app.dispatch_action(Action::SwitchProfile {
            window,
            profile: side.clone(),
        })
        .unwrap();
        world.pump();
        assert!(
            app.engine_profile(&side).is_some(),
            "an explicit user action must reset the bounded recovery counter"
        );
    }

    #[test]
    fn private_window_rebinds_unloaded_sibling_releases_handle_and_recovery_keeps_new_tab_waiter() {
        use ardia_engine::BrowserEngine;
        use ardia_state::actions::{Action, NewTab};
        use ardia_state::windows::WindowKind;

        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let window = app.store().snapshot().window_order[0].clone();
        let work = app
            .dispatch_action(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        let side = app
            .dispatch_action(Action::CreateProfile {
                name: "Side".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("side profile");
        app.dispatch_action(Action::ShareProfileData {
            profile: side.clone(),
            with: work.clone(),
        })
        .unwrap();
        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        })
        .unwrap();
        world.pump();

        let private_window = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Incognito,
                profile: Some(work.clone()),
                url: Some("https://private.example/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .expect("private window");
        world.pump();
        let private_profile = app
            .store()
            .snapshot()
            .window(private_window.as_str())
            .expect("private window in state")
            .profile_id
            .clone();
        let old_private_engine = app
            .engine_profile(&private_profile)
            .expect("old private profile loaded");
        let old_work_engine = app.engine_profile(&work).expect("work loaded");
        assert!(app.engine_profile(&side).is_none());

        let private_tab = app
            .store()
            .snapshot()
            .tabs
            .values()
            .find(|tab| tab.profile_id == private_profile)
            .expect("private tab")
            .id
            .clone();
        let closing = app.pages_closed_by(&Action::ShareProfileData {
            profile: work.clone(),
            with: ProfileId::default_profile(),
        });
        assert!(
            closing.unloaded.contains(&private_tab),
            "sharing profile data must include associated private tabs in leave confirmation"
        );

        app.dispatch_action(Action::ShareProfileData {
            profile: work,
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.pump();
        let new_private_engine = app
            .engine_profile(&private_profile)
            .expect("rebound private profile loaded");
        assert_ne!(
            new_private_engine, old_private_engine,
            "sharing a space's data must rebind existing private windows to the new data folder"
        );

        app.dispatch_action(Action::ShareProfileData {
            profile: side,
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.pump();
        assert!(
            world.engine.profile_info(old_work_engine).is_err(),
            "moving an unloaded sibling off an orphaned folder must release the abandoned engine handle"
        );

        let late_a = app
            .dispatch_action(Action::CreateProfile {
                name: "Late A".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("late a");
        let late_b = app
            .dispatch_action(Action::CreateProfile {
                name: "Late B".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("late b");
        app.dispatch_action(Action::ShareProfileData {
            profile: late_b.clone(),
            with: late_a.clone(),
        })
        .unwrap();
        let late_raw = app.store().snapshot().engine_profile(&late_a);
        let late_folder =
            crate::reconcile::canonical_profile_folder(&app.store().snapshot(), &late_a);
        let late_wait = {
            let mut bridge = app.bridge.lock();
            bridge.next_profile_wait = bridge.next_profile_wait.wrapping_add(1).max(1);
            bridge.next_profile_wait
        };
        app.dispatch_action(Action::ShareProfileData {
            profile: late_a.clone(),
            with: ProfileId::default_profile(),
        })
        .unwrap();
        let late_handle = futures::executor::block_on(world.engine.load_profile(&late_folder))
            .expect("late handle");
        app.profile_ready(
            &late_a,
            late_wait,
            crate::reconcile::ExpectedProfile::Regular(late_raw),
            Ok(late_handle),
        );
        app.dispatch_action(Action::ShareProfileData {
            profile: late_b,
            with: ProfileId::default_profile(),
        })
        .unwrap();
        world.pump();
        assert!(
            world.engine.profile_info(late_handle).is_err(),
            "a late load completing while a sibling stays unloaded must be orphaned and released once that sibling moves off"
        );

        let extension_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let extension_counter = extension_calls.clone();
        world
            .engine
            .set_service_handler("ac_extensions_list", move |_, _| {
                extension_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(serde_json::json!({ "extensions": [] }))
            });
        let third = app
            .dispatch_action(Action::CreateProfile {
                name: "Third".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("third profile");
        app.dispatch_action(Action::SwitchProfile {
            window: window.clone(),
            profile: third.clone(),
        })
        .unwrap();
        world.pump();
        let third_engine = app.engine_profile(&third).expect("third loaded");
        let pending_tab = app
            .dispatch_action(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("about:blank".into()),
                    profile: Some(third.clone()),
                    ..NewTab::default()
                },
            })
            .unwrap()
            .tab
            .expect("new tab");
        world.engine.gate().hold_services(&["ac_extensions_list"]);
        app.bridge.lock().new_tab_pages.forget_profile(&third);
        app.settle_new_tab_page(&window, &pending_tab);
        assert!(app.bridge.lock().new_tab_pages.has_waiter(&third));
        app.forget_engine_profile(third_engine);
        assert!(
            app.bridge.lock().new_tab_pages.has_waiter(&third),
            "stale engine profile recovery must preserve pending New Tab override waiters"
        );
        world.engine.gate().stop_holding();
        let before_reload = extension_calls.load(std::sync::atomic::Ordering::SeqCst);
        let _ = app.resolve_profile(&third);
        world.pump();
        assert!(
            extension_calls.load(std::sync::atomic::Ordering::SeqCst) > before_reload,
            "reloading the recovered profile must re-fetch extensions to fulfill the preserved New Tab waiter"
        );
    }
}
