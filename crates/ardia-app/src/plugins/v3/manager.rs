use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ardia_shell::{DirectorySource, RuntimeConfig, ShellRuntime, ThemePalette};
use ardia_telemetry::plugins_v3::{self as telemetry, Event, Failure, Timing};
use ardia_ui::plugins::disclosure::OptionSwitch;
use ardia_ui::shell_widgets::{WidgetPolicy, plugin_widgets};
use parking_lot::{Mutex, RwLock};

use super::discovery::{self, Source};
use super::env::V3Env;
use super::grants::{self, GrantBook};
use super::host::{self, CtxParts, PluginCtx, ThemeInfo};
use super::manifest::ManifestV3;
use super::pillars::{self, Pillars};
use super::ui::{UiOp, UiSink};
use super::{declared, options, theme_files};

pub const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
pub const STOP_TIMEOUT: Duration = Duration::from_secs(2);
pub const SHUTDOWN_BUDGET: Duration = Duration::from_secs(4);
pub const CLOSING: &str = "Ardia is closing";
pub const STALE_REVIEW: &str =
    "It changed while you were reviewing it. Check What it gets on its page, then turn it on.";

#[path = "manager_ops.rs"]
mod ops;
#[path = "manager_park.rs"]
mod park;
#[path = "manager_safe.rs"]
mod safe;

#[path = "manager_catalog.rs"]
mod catalog;
#[path = "manager_delivery.rs"]
mod delivery;
#[path = "manager_entry.rs"]
mod entry;
#[path = "manager_updates.rs"]
mod updates;
#[path = "manager_upgrade.rs"]
pub mod upgrade;

use entry::{Entry, still_approved};

pub use ops::theme_info;
pub use safe::Inspected;

pub struct ManagerConfig {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub isolated: bool,
    pub persist_grants: bool,
}

struct Live {
    ctx: Arc<PluginCtx>,
    runtime: ShellRuntime,
    pillars: Option<Arc<Pillars>>,
}

struct Running {
    manifest: ManifestV3,
    effective: grants::Effective,
    live: Option<Live>,
    source: Source,
    dir: PathBuf,
}

struct BootTheme {
    plugin: String,
    theme: String,
    dir: PathBuf,
    manifest: ManifestV3,
}

fn boot_theme(roots: &[(PathBuf, Source)], book: &GrantBook) -> Option<BootTheme> {
    let last = book.last_default()?;
    let grants = book.get(&last.plugin)?;
    roots.iter().find_map(|(root, _)| {
        let dir = root.join(&last.plugin);
        let manifest = discovery::load(&dir, &last.plugin)?.ok()?;
        let shown = manifest
            .default_theme()
            .is_some_and(|theme| theme.id == last.theme);
        (shown && grants::effective(&manifest, grants).enabled).then(|| BootTheme {
            plugin: last.plugin.clone(),
            theme: last.theme.clone(),
            dir,
            manifest,
        })
    })
}

#[derive(Clone, Default)]
struct PushedPalette {
    palette: Option<ThemePalette>,
    revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IntactCacheEntry {
    digest: String,
    stamp: super::official::TreeStamp,
    intact: bool,
    verified_at: Instant,
}

impl IntactCacheEntry {
    fn is_fresh(&self) -> bool {
        #[cfg(unix)]
        {
            let _ = self.verified_at;
            true
        }
        #[cfg(not(unix))]
        {
            self.verified_at.elapsed() < std::time::Duration::from_secs(30)
        }
    }
}

pub struct Manager {
    config: ManagerConfig,
    env: Arc<dyn V3Env>,
    ui: Arc<dyn UiSink>,
    theme: Arc<RwLock<ThemeInfo>>,
    palette: RwLock<PushedPalette>,
    book: Mutex<GrantBook>,
    boot: Mutex<Option<BootTheme>>,
    discovering: AtomicBool,
    plugins: Mutex<BTreeMap<String, Entry>>,
    lifecycle: Mutex<()>,
    stopped: AtomicBool,
    pending_work: AtomicUsize,
    folder_watch: Mutex<Option<Arc<crate::folder_watch::FolderWatcher>>>,
    journal: Arc<super::event_journal::EventJournal>,
    journal_watch: Mutex<Option<super::env::Guard>>,
    profile_gate: Arc<host::storage::ProfileStoreGate>,
    file_image_limiter: Arc<crate::shell::ImageFetchLimiter>,
    image_budgets: Mutex<BTreeMap<String, Arc<super::image_loader::PluginImageBudget>>>,
    cdp_routes: Arc<host::cdp::Routes>,
    pillar_shared: Arc<pillars::Shared>,
    safe_mode: Mutex<Option<super::safe_mode::SafeModeReason>>,
    safe_mode_wish: Mutex<Option<super::safe_mode::SafeModeWish>>,
    reload_times: Mutex<BTreeMap<String, f64>>,
    hot: Mutex<Option<Arc<super::hot_reload::HotReloader>>>,
    programs: Arc<super::programs::Linker>,
    official_installs: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
    official_transport: Mutex<Option<Arc<dyn crate::plugins::official::Download>>>,
    intact_cache: Mutex<BTreeMap<String, IntactCacheEntry>>,
    #[cfg(test)]
    tree_hashes_before: AtomicUsize,
    #[cfg(test)]
    hashes_during_discovery: AtomicUsize,
}

struct WorkGuard(Arc<Manager>);

impl WorkGuard {
    fn enter(manager: &Arc<Manager>) -> Self {
        manager.pending_work.fetch_add(1, Ordering::AcqRel);
        WorkGuard(Arc::clone(manager))
    }
}

impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.0.pending_work.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Manager {
    pub fn new(config: ManagerConfig, env: Arc<dyn V3Env>, ui: Arc<dyn UiSink>) -> Arc<Manager> {
        let book = if config.persist_grants {
            GrantBook::load(&config.data_dir)
        } else {
            GrantBook::in_memory()
        };
        let boot = boot_theme(
            &discovery::roots(&config.data_dir, &config.config_dir),
            &book,
        );
        let pillar_shared =
            pillars::Shared::new(&config.data_dir, Arc::clone(&env), config.persist_grants);
        let programs = Arc::new(super::programs::Linker::new(
            &config.data_dir,
            config.isolated,
        ));
        let official_transport = updates::transport(config.isolated);
        let journal = Arc::new(super::event_journal::EventJournal::open(
            &config.data_dir,
            config.persist_grants,
        ));
        #[cfg(test)]
        let tree_hashes_before = crate::plugins::official::tree_hashes_beneath(
            &discovery::roots(&config.data_dir, &config.config_dir)[1].0,
        );
        let manager = Arc::new(Manager {
            config,
            env,
            ui,
            theme: Arc::new(RwLock::new(theme_info(&ThemePalette::default(), true, 0))),
            palette: RwLock::new(PushedPalette::default()),
            book: Mutex::new(book),
            boot: Mutex::new(boot),
            discovering: AtomicBool::new(true),
            plugins: Mutex::new(BTreeMap::new()),
            lifecycle: Mutex::new(()),
            stopped: AtomicBool::new(false),
            pending_work: AtomicUsize::new(0),
            folder_watch: Mutex::new(None),
            journal,
            journal_watch: Mutex::new(None),
            profile_gate: Arc::default(),
            file_image_limiter: crate::shell::ImageFetchLimiter::new(
                super::image_loader::MAX_CONCURRENT_FILE_IMAGE_LOADS,
            ),
            image_budgets: Mutex::new(BTreeMap::new()),
            cdp_routes: Arc::default(),
            pillar_shared,
            safe_mode: Mutex::new(None),
            safe_mode_wish: Mutex::new(None),
            reload_times: Mutex::new(BTreeMap::new()),
            hot: Mutex::new(None),
            programs,
            official_installs: Mutex::new(BTreeMap::new()),
            official_transport: Mutex::new(official_transport),
            intact_cache: Mutex::new(BTreeMap::new()),
            #[cfg(test)]
            tree_hashes_before: AtomicUsize::new(tree_hashes_before),
            #[cfg(test)]
            hashes_during_discovery: AtomicUsize::new(0),
        });
        manager.start_journal_watch();
        manager
    }

    #[cfg(test)]
    pub(super) fn folder_watcher(&self) -> Option<Arc<crate::folder_watch::FolderWatcher>> {
        self.folder_watch.lock().clone()
    }

    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.pending_work.load(Ordering::Acquire) == 0
    }

    #[cfg(test)]
    pub fn intact_hash_passes(&self) -> usize {
        crate::plugins::official::tree_hashes_beneath(&self.official_root())
            - self.tree_hashes_before.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn intact_hash_passes_during_discovery(&self) -> usize {
        self.hashes_during_discovery.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn reset_intact_hash_passes(&self) {
        self.tree_hashes_before.store(
            crate::plugins::official::tree_hashes_beneath(&self.official_root()),
            Ordering::Release,
        );
    }

    #[cfg(test)]
    pub fn theme_snapshot(&self) -> (ThemeInfo, Option<ThemePalette>, u64) {
        let pushed = self.palette.read();
        (
            self.theme.read().clone(),
            pushed.palette.clone(),
            pushed.revision,
        )
    }

    #[cfg(test)]
    pub fn runtime_palette(&self, id: &str) -> Option<Arc<ardia_shell::ThemePalette>> {
        self.plugins
            .lock()
            .get(id)
            .and_then(|entry| entry.running.as_ref())
            .and_then(|running| running.live.as_ref())
            .map(|live| live.runtime.palette())
    }

    pub fn roots(&self) -> [(PathBuf, Source); 2] {
        discovery::roots(&self.config.data_dir, &self.config.config_dir)
    }

    pub fn start(self: &Arc<Self>) {
        let started = Instant::now();
        self.start_journal_watch();
        self.discover();
        self.recover_parked();
        telemetry::took(Timing::Discovery, started.elapsed());
        #[cfg(test)]
        self.hashes_during_discovery
            .store(self.intact_hash_passes(), Ordering::Release);
        let keep: BTreeSet<String> = self
            .ids()
            .into_iter()
            .filter(|id| {
                self.effective(id)
                    .is_some_and(|effective| effective.enabled)
            })
            .collect();
        let launching = if self.refuses_in_safe_mode() {
            BTreeSet::new()
        } else {
            keep.clone()
        };
        self.warm_intact_cache_except(&launching);
        self.pillar_shared.reconcile_orphans(keep);
        self.pillar_shared.set_safe(self.refuses_in_safe_mode());
        self.reconcile_programs_at_start();
        self.migrate_at_start();
        let mut ids = self.ids();
        ids.sort_by_key(|id| {
            self.manifest(id)
                .is_some_and(|manifest| manifest.runs_code())
        });
        for id in ids {
            if self.refuses_in_safe_mode()
                || !self.effective(&id).is_some_and(|grant| grant.enabled)
            {
                let reason = self
                    .start_problem(&id)
                    .unwrap_or("Turned off in Settings › Plugins.");
                log::info!(target: "ardia_app::plugins::v3", "{id} skipped: {reason}");
            } else if let Err(problem) = self.enable(&id) {
                log::warn!(target: "ardia_app::plugins::v3", "{id} didn't start: {problem}");
            }
        }
        self.settle_declared_at_start();
        self.watch_folders();
        self.start_hot_reload();
        self.warm_intact_cache();
        self.env.changed();
        self.update_plugins_for_browser(crate::cli::app_version());
    }

    pub fn profiles_changed(&self) {
        self.pillar_shared.profiles_changed();
    }

    #[cfg(test)]
    pub fn flush_journal(&self) {
        self.journal.flush();
    }

    fn drop_profile_stores(&self, profile: &str) {
        self.profile_gate.revoke_with(profile, || {
            let running: Vec<Arc<PluginCtx>> = self
                .plugins
                .lock()
                .values()
                .filter_map(|entry| {
                    let live = entry.running.as_ref()?.live.as_ref()?;
                    Some(Arc::clone(&live.ctx))
                })
                .collect();
            for ctx in running {
                ctx.stores.invalidate_profile_locked(profile);
            }
        });
    }

    pub(super) fn start_journal_watch(self: &Arc<Self>) {
        if self.closing() || self.journal_watch.lock().is_some() {
            return;
        }
        if let Some(state) = self.env.state() {
            self.journal.prime(&state);
        }
        let journal = Arc::clone(&self.journal);
        let data_dir = self.config.data_dir.clone();
        let weak = Arc::downgrade(self);
        let guard = self.env.watch_updates(Box::new(move |update| {
            let deleted_profiles =
                journal.observe_update(&update.state, &update.history_deleted_profiles);
            for profile in deleted_profiles {
                if let Some(manager) = weak.upgrade() {
                    manager.drop_profile_stores(&profile);
                }
                journal.enqueue_wipe_profile(data_dir.clone(), profile);
            }
        }));
        let mut slot = self.journal_watch.lock();
        if self.closing() || slot.is_some() {
            return;
        }
        *slot = guard;
    }

    pub fn discover(&self) {
        let _serial = self.lifecycle.lock();
        self.discover_locked();
    }

    fn discover_locked(&self) {
        let found = self.discovered();
        let listed: BTreeSet<String> = found.iter().map(|found| found.id.clone()).collect();
        let mut fresh = Vec::new();
        let mut stale = Vec::new();
        let mut dropped = Vec::new();
        let mut reshaped = Vec::new();
        {
            let book = self.book.lock();
            let mut plugins = self.plugins.lock();
            stale.extend(
                plugins
                    .iter()
                    .filter(|(id, entry)| entry.running.is_some() && !listed.contains(*id))
                    .map(|(id, _)| id.clone()),
            );
            plugins.retain(|id, entry| {
                let kept = entry.running.is_some() || listed.contains(id);
                if !kept {
                    dropped.push(id.clone());
                }
                kept
            });
            for found in found {
                if found
                    .manifest
                    .as_ref()
                    .is_err_and(|problems| !problems.is_empty())
                {
                    telemetry::failed(Failure::Manifest);
                }
                match plugins.get_mut(&found.id) {
                    Some(entry) => {
                        let hash_of = |found: &super::discovery::Found| {
                            found
                                .manifest
                                .as_ref()
                                .ok()
                                .map(ManifestV3::capability_hash)
                        };
                        match entry.running.as_ref() {
                            Some(running)
                                if !still_approved(&found, running, book.get(&found.id)) =>
                            {
                                stale.push(found.id.clone());
                            }
                            Some(_) if hash_of(&entry.found) != hash_of(&found) => {
                                reshaped.push(found.id.clone());
                            }
                            _ => {}
                        }
                        entry.rediscovered(found);
                    }
                    None => {
                        telemetry::note(Event::Discovered);
                        let awaiting = found.manifest.is_ok() && book.get(&found.id).is_none();
                        if awaiting {
                            telemetry::note(Event::AwaitingReview);
                            fresh.push(
                                found
                                    .manifest
                                    .as_ref()
                                    .map(|manifest| manifest.name.clone())
                                    .unwrap_or_default(),
                            );
                        }
                        plugins.insert(
                            found.id.clone(),
                            Entry {
                                found,
                                running: None,
                                failure: None,
                                unsaved: Vec::new(),
                                announced: awaiting,
                            },
                        );
                    }
                }
            }
        }
        for id in &dropped {
            self.retire_leftovers(id);
            self.retire_declared(id);
        }
        for id in &stale {
            self.stop_stale(id);
            if !self.parks(id) {
                self.retire_declared(id);
            }
        }
        if !stale.is_empty() {
            self.plugins
                .lock()
                .retain(|id, entry| entry.running.is_some() || listed.contains(id));
        }
        let mut restyled = false;
        for id in &reshaped {
            let Some((before, manifest)) = self.reshape_running(id) else {
                continue;
            };
            if let Err(problem) = self.apply_declared(id, &manifest) {
                log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
            }
            restyled |= !before.themes.is_empty() || !manifest.themes.is_empty();
        }
        if restyled {
            self.env.themes_changed();
        }
        for name in fresh {
            self.env.toast(
                &format!("{name} wants access"),
                "Review what it can do in Settings › Plugins, then turn it on.",
            );
        }
    }

    fn reshape_running(&self, id: &str) -> Option<(ManifestV3, ManifestV3)> {
        let book = self.book.lock();
        let mut plugins = self.plugins.lock();
        let entry = plugins.get_mut(id)?;
        let manifest = entry.found.manifest.as_ref().ok()?.clone();
        let running = entry.running.as_mut()?;
        if running.manifest.runs_code() || manifest.runs_code() {
            return None;
        }
        let effective = grants::effective(&manifest, book.get(id)?);
        let before = std::mem::replace(&mut running.manifest, manifest.clone());
        running.effective = effective;
        Some((before, manifest))
    }

    fn manifest(&self, id: &str) -> Option<ManifestV3> {
        self.plugins
            .lock()
            .get(id)
            .and_then(|entry| entry.found.manifest.as_ref().ok().cloned())
    }

    fn folder(&self, id: &str) -> Option<PathBuf> {
        self.plugins
            .lock()
            .get(id)
            .map(|entry| entry.found.dir.clone())
    }

    fn effective(&self, id: &str) -> Option<grants::Effective> {
        let manifest = self.manifest(id)?;
        let book = self.book.lock();
        Some(grants::effective(&manifest, book.get(id)?))
    }

    fn start_problem(&self, id: &str) -> Option<&'static str> {
        if self.refuses_in_safe_mode() {
            return Some(super::safe_mode::SAFE_MODE_ON);
        }
        if self.manifest(id).is_none() {
            return Some("Couldn't load plugin.json. Check Settings › Plugins for details.");
        }
        let approved = self
            .book
            .lock()
            .get(id)
            .is_some_and(|grants| !grants.approved.is_empty());
        (!approved).then_some(
            "Not approved. In Settings › Plugins, review What it gets and turn the plugin on.",
        )
    }

    pub fn running(&self, id: &str) -> Option<Arc<PluginCtx>> {
        self.plugins.lock().get(id).and_then(|entry| {
            entry
                .running
                .as_ref()
                .and_then(|running| running.live.as_ref())
                .map(|live| Arc::clone(&live.ctx))
        })
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.plugins
            .lock()
            .get(id)
            .is_some_and(|entry| entry.running.is_some())
    }

    fn active(&self, id: &str) -> Option<(ManifestV3, grants::Effective)> {
        self.plugins.lock().get(id).and_then(|entry| {
            entry
                .running
                .as_ref()
                .map(|running| (running.manifest.clone(), running.effective))
        })
    }

    pub fn ids(&self) -> Vec<String> {
        self.plugins.lock().keys().cloned().collect()
    }

    pub fn enable(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let _serial = self.lifecycle.lock();
        self.enable_locked(id)
    }

    fn enable_locked(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let started = self.start_locked(id);
        if let Err(problem) = &started
            && !self.closing()
        {
            if self.wants_to_run(id)
                && let Some(entry) = self.plugins.lock().get_mut(id)
            {
                entry.failure = Some(problem.clone());
            }
            self.refresh_hot();
        }
        started
    }

    fn start_locked(self: &Arc<Self>, id: &str) -> Result<(), String> {
        if self.closing() {
            return Err(CLOSING.into());
        }
        if self.refuses_in_safe_mode() {
            return Err(super::safe_mode::SAFE_MODE_ON.into());
        }
        if self.is_running(id) {
            return Ok(());
        }
        let started = Instant::now();
        let (dir, source, manifest) = {
            let plugins = self.plugins.lock();
            let entry = plugins
                .get(id)
                .ok_or_else(|| format!("there's no plugin {id}"))?;
            let manifest = entry
                .found
                .manifest
                .clone()
                .map_err(|problems| problems.join("; "))?;
            (entry.found.dir.clone(), entry.found.source, manifest)
        };
        let (manifest, launch_pin) = self.runtime_manifest(id, &dir, manifest)?;
        let effective = {
            let book = self.book.lock();
            let grants = book
                .get(id)
                .ok_or("it hasn't been approved in Settings › Plugins")?;
            grants::effective(&manifest, grants)
        };
        if !effective.enabled {
            return Err("it's turned off or asks for new access".into());
        }
        self.refresh_official_approval(id, &manifest, launch_pin.is_some());
        let theme_problems = theme_files::check_themes(&dir, &manifest);
        if !theme_problems.is_empty() {
            telemetry::failed(Failure::Manifest);
            return Err(theme_problems.join("; "));
        }
        if !manifest.runs_code() {
            return self.start_declarative(id, manifest, effective, source, dir, started);
        }
        let storage_dir = host::storage::storage_dir(&self.config.data_dir, id);
        std::fs::create_dir_all(&storage_dir).map_err(|error| {
            format!("Couldn't create the plugin's storage folder. Check its permissions. {error}")
        })?;
        let ctx = PluginCtx::new(CtxParts {
            id: id.to_owned(),
            dir: dir.clone(),
            storage_dir,
            config_dir: self.config.config_dir.clone(),
            manifest: manifest.clone(),
            effective,
            isolated: self.config.isolated,
            env: Arc::clone(&self.env),
            ui: Arc::clone(&self.ui),
            theme: Arc::clone(&self.theme),
            cdp_routes: Arc::clone(&self.cdp_routes),
            journal: Arc::clone(&self.journal),
            profile_gate: Arc::clone(&self.profile_gate),
        });
        let pillars = if pillars::wanted(&manifest) {
            match Pillars::new(&ctx, &self.pillar_shared) {
                Ok(pillars) => {
                    pillars.prime();
                    let parked = Arc::clone(&pillars);
                    ctx.teardown.on_close(Box::new(move || parked.park()));
                    Some(pillars)
                }
                Err(problem) => {
                    ctx.teardown.close();
                    return Err(problem);
                }
            }
        } else {
            None
        };
        let mut modules = host::modules(&ctx, pillars.as_ref());
        modules.extend(self.programs_module(&ctx));
        let widgets = plugin_widgets(&WidgetPolicy {
            tab_viewport: effective.tab_viewport,
            webview_origins: if effective.webview_origins {
                manifest.capabilities.webview.clone()
            } else {
                Vec::new()
            },
        });
        let image_budget = Arc::clone(
            self.image_budgets
                .lock()
                .entry(id.to_owned())
                .or_insert_with(|| {
                    super::image_loader::PluginImageBudget::new(
                        super::image_loader::MAX_PLUGIN_IMAGE_DECODED_BYTES,
                    )
                }),
        );
        let mut config = RuntimeConfig::new(Arc::new(DirectorySource::new(dir.clone())))
            .widgets(Arc::new(widgets))
            .image_loader(super::image_loader::plugin_image_loader(
                &ctx,
                image_budget,
                Arc::clone(&self.file_image_limiter),
            ))
            .carry(crate::counted::stamp, crate::counted::deliver_stamped);
        config.thread_name = format!("ardia-plugin-{id}");
        let started_palette = self.palette.read().clone();
        if let Some(palette) = started_palette.palette.clone() {
            config = config.palette(palette);
        }
        for module in &modules {
            config = config.host_module(module.clone());
        }
        let runtime = match ShellRuntime::spawn(config) {
            Ok(runtime) => runtime,
            Err(error) => {
                ctx.teardown.close();
                telemetry::failed(Failure::Runtime);
                return Err(error.message);
            }
        };
        ctx.attach(&runtime, &modules);
        if let Some(main) = manifest.main.as_deref()
            && let Err(error) = runtime.load_while(main, LOAD_TIMEOUT, || !self.closing())
        {
            ctx.teardown.close();
            self.ui.send(UiOp::Release { owner: ctx.owner() });
            ctx.detach();
            if self.closing() {
                runtime.shutdown(Duration::ZERO);
                return Err(CLOSING.into());
            }
            runtime.shutdown(STOP_TIMEOUT);
            telemetry::failed(Failure::Entrypoint);
            return Err(format!("{main}: {}", error.message));
        }
        self.mount_contributions(&ctx, &runtime);
        let current_palette = self.palette.read();
        let mut plugins = self.plugins.lock();
        let refused = if self.closing() {
            Some(CLOSING.to_owned())
        } else if !plugins.contains_key(id) {
            Some(format!("{id} was removed while it started"))
        } else {
            None
        };
        if let Some(problem) = refused {
            drop(plugins);
            drop(current_palette);
            ctx.teardown.close();
            self.ui.send(UiOp::Release { owner: ctx.owner() });
            ctx.detach();
            runtime.shutdown(if self.closing() {
                Duration::ZERO
            } else {
                STOP_TIMEOUT
            });
            return Err(problem);
        }
        let joined = (Arc::clone(&ctx), runtime.clone());
        if let Some(entry) = plugins.get_mut(id) {
            entry.failure = None;
            entry.running = Some(Running {
                manifest: manifest.clone(),
                effective,
                live: Some(Live {
                    ctx,
                    runtime,
                    pillars: pillars.clone(),
                }),
                source,
                dir,
            });
        }
        drop(plugins);
        if current_palette.revision != started_palette.revision
            && let Some(palette) = current_palette.palette.clone()
        {
            let (ctx, runtime) = joined;
            runtime.set_palette(palette);
            let info = self.theme.read().to_json();
            ctx.emit(host::theme::MODULE, host::theme::CHANGED, &info);
        }
        drop(current_palette);
        self.env.theme_stale();
        if let Some(pillars) = &pillars {
            pillars.start();
        }
        self.refresh_hot();
        let verified_cli = id == super::CONTROL_PLUGIN && launch_pin.is_some();
        self.link_programs(id, launch_pin);
        if verified_cli {
            self.restore_control_after_start(&manifest);
        }
        self.finish_start(id, &manifest, started);
        Ok(())
    }

    fn start_declarative(
        &self,
        id: &str,
        manifest: ManifestV3,
        effective: grants::Effective,
        source: Source,
        dir: PathBuf,
        started: Instant,
    ) -> Result<(), String> {
        {
            let mut plugins = self.plugins.lock();
            if self.closing() {
                return Err(CLOSING.into());
            }
            let Some(entry) = plugins.get_mut(id) else {
                return Err(format!("{id} was removed while it started"));
            };
            entry.failure = None;
            entry.running = Some(Running {
                manifest: manifest.clone(),
                effective,
                live: None,
                source,
                dir,
            });
        }
        self.refresh_hot();
        self.finish_start(id, &manifest, started);
        Ok(())
    }

    fn finish_start(&self, id: &str, manifest: &ManifestV3, started: Instant) {
        telemetry::note(Event::Enabled);
        telemetry::took(Timing::Enable, started.elapsed());
        if let Err(problem) = self.apply_declared(id, manifest) {
            log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
            if let Some(entry) = self.plugins.lock().get_mut(id)
                && !entry.unsaved.contains(&problem)
            {
                entry.unsaved.push(problem);
            }
        }
        if !manifest.themes.is_empty() {
            self.remember_default();
            self.env.themes_changed();
        }
    }

    pub fn disable(&self, id: &str) -> bool {
        let _serial = self.lifecycle.lock();
        self.disable_locked(id)
    }

    fn stop_locked(&self, id: &str, retire: bool) -> bool {
        let running = self
            .plugins
            .lock()
            .get_mut(id)
            .and_then(|entry| entry.running.take());
        let Some(Running { manifest, live, .. }) = running else {
            return false;
        };
        let started = Instant::now();
        if let Some(Live {
            ctx,
            runtime,
            pillars,
        }) = live
        {
            if let Some(pillars) = pillars.filter(|_| retire) {
                pillars.retire();
            }
            ctx.teardown.close();
            self.ui.send(UiOp::Release { owner: ctx.owner() });
            ctx.detach();
            if !runtime.shutdown(STOP_TIMEOUT) {
                telemetry::failed(Failure::Teardown);
            }
        }
        if !manifest.themes.is_empty() {
            self.remember_default();
            self.env.themes_changed();
        }
        self.refresh_hot();
        telemetry::note(Event::Disabled);
        telemetry::took(Timing::Teardown, started.elapsed());
        true
    }

    fn closing(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

impl Manager {
    pub fn is_discovering(&self) -> bool {
        self.discovering.load(Ordering::Acquire)
    }

    fn settle_declared_at_start(&self) {
        let safe = self.refuses_in_safe_mode();
        {
            let _serial = self.lifecycle.lock();
            if !safe {
                let leftover = self.book.lock().declared_ids();
                for id in leftover {
                    if !self.is_running(&id) && !self.parks(&id) {
                        self.retire_declared(&id);
                    }
                }
            }
        }
        let booted = self.boot.lock().take().is_some();
        self.discovering.store(false, Ordering::Release);
        if booted && !safe {
            self.remember_default();
        }
        self.env.themes_changed();
    }

    fn file_keys(&self) -> BTreeSet<String> {
        crate::plugins::defaults::file_keys(&self.config.config_dir)
    }

    fn update_settings(&self, patch: declared::Patch) {
        if patch.is_empty() {
            return;
        }
        if let Err(problem) = self.env.dispatch(ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch(patch),
            from_sync: false,
        }) {
            log::warn!(target: "ardia_app::plugins::v3", "a plugin's settings weren't changed: {problem}");
        }
    }

    fn apply_declared(&self, id: &str, manifest: &ManifestV3) -> Result<(), String> {
        let claims_default = manifest.default_theme().is_some();
        if !manifest.declares_settings() && !claims_default {
            self.retire_declared(id);
            return Ok(());
        }
        let hash = manifest.capability_hash();
        let browser = self.env.state();
        let file_keys = self.file_keys();
        let patch = {
            let mut book = self.book.lock();
            let on = options::enabled(manifest, book.option_choices(id));
            let wanted = options::wanted_settings(manifest, &on);
            let mut all = book.all_declared().clone();
            let mut record = all.get(id).cloned().unwrap_or_default();
            if claims_default && record.default_claim == 0 {
                record.default_claim = book.next_claim();
            }
            let mut patch = declared::Patch::new();
            if let Some(browser) = browser.as_ref() {
                let keys = if record.applied_for == hash {
                    let before = options::wanted_settings(manifest, &record.options);
                    Some(options::changed_keys(&before, &wanted))
                } else {
                    None
                };
                if keys.as_ref().is_none_or(|keys| !keys.is_empty()) {
                    all.insert(id.to_owned(), record);
                    patch = match keys.as_ref() {
                        None => declared::plan_restore(id, &mut all, &browser.settings, &file_keys),
                        Some(keys) => declared::plan_restore_keys(
                            id,
                            keys,
                            &mut all,
                            &browser.settings,
                            &file_keys,
                        ),
                    };
                    record = all.remove(id).unwrap_or_default();
                    let restored = declared::settled(&browser.settings, &patch);
                    let reapplied: Vec<_> = wanted
                        .iter()
                        .filter(|setting| {
                            keys.as_ref().is_none_or(|keys| keys.contains(&setting.key))
                        })
                        .cloned()
                        .collect();
                    let (applied, steps) = declared::plan_apply(&restored, &reapplied, &file_keys);
                    for (key, value) in applied {
                        patch.retain(|(known, _)| *known != key);
                        patch.push((key, value));
                    }
                    record.settings.extend(steps);
                }
                record.applied_for = hash;
                record.options = on;
            }
            all.insert(id.to_owned(), record);
            book.put_declared(all)?;
            patch
        };
        self.update_settings(patch);
        Ok(())
    }

    pub fn set_option(self: &Arc<Self>, id: &str, option: &str, on: bool) -> bool {
        let Some(manifest) = self.manifest(id) else {
            return false;
        };
        let (saved, landed) = self.write_book_at(|book| book.set_option(&manifest, option, on));
        match saved {
            Ok(true) => {}
            Ok(false) => return false,
            Err(problem) => {
                self.report(id, &problem, landed);
                return false;
            }
        }
        let guard = WorkGuard::enter(self);
        let id = id.to_owned();
        let restyles = manifest
            .option(option)
            .is_some_and(|option| option.theme.is_some());
        let applied =
            crate::counted::thread_under("ardia-plugins-v3", crate::counted::token(), move || {
                let guard = guard;
                guard.0.apply_option_change(&id, restyles);
                guard.0.env.changed();
            });
        if applied.is_err() {
            log::warn!(target: "ardia_app::plugins::v3", "couldn't apply a plugin option change");
        }
        true
    }

    fn apply_option_change(&self, id: &str, restyles: bool) {
        let _serial = self.lifecycle.lock();
        let Some((manifest, _)) = self.active(id) else {
            return;
        };
        if let Err(problem) = self.apply_declared(id, &manifest) {
            log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
        }
        if restyles {
            self.env.themes_changed();
        }
    }

    fn options_on(&self, manifest: &ManifestV3) -> BTreeSet<String> {
        options::enabled(manifest, self.book.lock().option_choices(&manifest.id))
    }

    pub(super) fn retire_declared(&self, id: &str) {
        let Some(browser) = self.env.state() else {
            return;
        };
        let file_keys = self.file_keys();
        let patch = {
            let mut book = self.book.lock();
            if book
                .declared(id)
                .is_none_or(|record| record.settings.is_empty() && record.applied_for.is_empty())
            {
                return;
            }
            let mut all = book.all_declared().clone();
            let patch = declared::plan_restore(id, &mut all, &browser.settings, &file_keys);
            if let Err(problem) = book.put_declared(all) {
                log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
            }
            patch
        };
        self.update_settings(patch);
    }

    fn remember_default(&self) {
        if self.boot.lock().is_some() {
            return;
        }
        let shown = self
            .default_theme()
            .map(|(plugin, theme)| grants::LastDefault { plugin, theme });
        if let Err(problem) = self.book.lock().remember_default(shown) {
            log::warn!(target: "ardia_app::plugins::v3", "{problem}");
        }
    }

    pub fn default_theme(&self) -> Option<(String, String)> {
        if let Some(boot) = self.boot.lock().as_ref() {
            return Some((boot.plugin.clone(), boot.theme.clone()));
        }
        let book = self.book.lock();
        self.plugins
            .lock()
            .iter()
            .filter_map(|(id, entry)| {
                let running = entry.running.as_ref()?;
                let theme = running.manifest.default_theme()?;
                let claim = book.declared(id)?.default_claim;
                (claim > 0).then(|| (claim, id.clone(), theme.id.clone()))
            })
            .max_by_key(|(claim, _, _)| *claim)
            .map(|(_, plugin, theme)| (plugin, theme))
    }

    fn active_theme(&self, plugin: &str, id: &str) -> Option<(PathBuf, ManifestV3)> {
        let offers = |manifest: &ManifestV3| manifest.themes.iter().any(|theme| theme.id == id);
        if let Some(boot) = self.boot.lock().as_ref()
            && boot.plugin == plugin
            && offers(&boot.manifest)
        {
            return Some((boot.dir.clone(), boot.manifest.clone()));
        }
        self.plugins.lock().get(plugin).and_then(|entry| {
            let running = entry.running.as_ref()?;
            offers(&running.manifest).then(|| (running.dir.clone(), running.manifest.clone()))
        })
    }

    pub fn theme_mark(&self, plugin: &str, id: &str) -> Option<String> {
        let (_, manifest) = self.active_theme(plugin, id)?;
        let hash = manifest.capability_hash();
        let signature = options::theme_signature(&manifest, &self.options_on(&manifest));
        Some(
            if manifest.options.iter().any(|option| option.theme.is_some()) {
                format!("v3:{hash}:{signature}")
            } else {
                format!("v3:{hash}")
            },
        )
    }

    pub fn theme_folder(&self, plugin: &str) -> Option<PathBuf> {
        if let Some(boot) = self.boot.lock().as_ref()
            && boot.plugin == plugin
        {
            return std::fs::canonicalize(&boot.dir).ok();
        }
        let dir = self
            .plugins
            .lock()
            .get(plugin)?
            .running
            .as_ref()
            .filter(|running| !running.manifest.themes.is_empty())?
            .dir
            .clone();
        std::fs::canonicalize(dir).ok()
    }

    pub fn theme_text(&self, plugin: &str, id: &str) -> Option<Result<(String, String), String>> {
        let (dir, manifest) = self.active_theme(plugin, id)?;
        let theme = manifest.themes.iter().find(|theme| theme.id == id)?;
        let on = self.options_on(&manifest);
        Some(
            options::compose(&dir, plugin, theme, &manifest, &on)
                .map(|text| (theme_files::label(plugin, theme), text)),
        )
    }
}

pub(super) fn option_switches(
    manifest: &ManifestV3,
    choices: Option<&options::Choices>,
) -> Vec<OptionSwitch> {
    let on = options::enabled(manifest, choices);
    manifest
        .options
        .iter()
        .map(|option| OptionSwitch {
            id: option.id.clone(),
            title: option.title.clone(),
            description: option.description.clone(),
            on: on.contains(&option.id),
        })
        .collect()
}
