use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_mobile_store::outbox::{self, OutboxAction};
use ardia_mobile_store::{SharedTab, Store};
use ardia_mobile_sync::companion::View;
use ardia_mobile_sync::{CachedSnapshot, SyncEngine, SyncError};
use parking_lot::Mutex;

use crate::core::OutboxReport;
use crate::error::CoreResult;
use crate::events::{CoreEvent, EventHub};
use crate::logging::{LogLevel, log};
use crate::sync::checked_text;

const ENGINE_PATIENCE: Duration = Duration::from_secs(2);

pub(crate) type SharedEngine = Arc<Mutex<SyncEngine>>;

#[derive(Clone)]
pub(crate) struct Desk {
    store: Arc<Store>,
    hub: Arc<EventHub>,
    group: Option<PathBuf>,
    turn: Arc<Mutex<()>>,
    announced_waiting: Arc<AtomicU32>,
    session: Arc<Mutex<Weak<Mutex<SyncEngine>>>>,
}

impl Desk {
    pub(crate) fn new(store: Arc<Store>, hub: Arc<EventHub>, group: Option<PathBuf>) -> Self {
        Self {
            store,
            hub,
            group,
            turn: Arc::new(Mutex::new(())),
            announced_waiting: Arc::new(AtomicU32::new(u32::MAX)),
            session: Arc::new(Mutex::new(Weak::new())),
        }
    }

    pub(crate) fn group(&self) -> Option<&std::path::Path> {
        self.group.as_deref()
    }

    pub(crate) fn attach(&self, engine: &SharedEngine) {
        *self.session.lock() = Arc::downgrade(engine);
    }

    pub(crate) fn ingest(&self, now: i64) -> CoreResult<OutboxReport> {
        let engine = self.session.lock().upgrade();
        let mut held = engine
            .as_ref()
            .and_then(|engine| engine.try_lock_for(ENGINE_PATIENCE));
        self.drain(held.as_deref_mut(), now)
    }

    pub(crate) fn drain_quietly(&self, engine: &mut SyncEngine, now: i64) {
        if self.drain(Some(engine), now).is_err() {
            log(LogLevel::Warn, "core.outbox.drain_failed", None);
        }
    }

    fn drain(&self, engine: Option<&mut SyncEngine>, now: i64) -> CoreResult<OutboxReport> {
        let Some(group) = self.group.as_deref() else {
            return Ok(OutboxReport::default());
        };
        let report = {
            let _turn = self.turn.lock();
            drain(&self.store, group, engine, now)?
        };
        self.announce(&report);
        Ok(report)
    }

    fn announce(&self, report: &OutboxReport) {
        if report.applied > 0 {
            self.hub.send(CoreEvent::OutboxIngested {
                count: report.applied,
            });
        }
        if report.refused > 0 || report.expired > 0 {
            self.hub.send(CoreEvent::OutboxDropped {
                refused: report.refused,
                expired: report.expired,
            });
        }
        if self
            .announced_waiting
            .swap(report.waiting, Ordering::AcqRel)
            != report.waiting
        {
            self.hub.send(CoreEvent::OutboxWaiting {
                count: report.waiting,
            });
        }
    }
}

enum Handoff {
    Delivered,
    Refused,
    Unavailable,
}

struct Directory {
    profiles: Vec<String>,
    default_profile: Option<String>,
    current_space: Option<String>,
    receivers: HashSet<String>,
}

impl Directory {
    fn of(view: &View, current_space: Option<String>) -> Self {
        Self {
            profiles: view.profiles.iter().map(|p| p.sync_id.clone()).collect(),
            default_profile: view
                .profiles
                .iter()
                .find(|p| p.is_default)
                .or_else(|| view.profiles.first())
                .map(|p| p.sync_id.clone()),
            current_space,
            receivers: view
                .devices
                .iter()
                .filter(|d| !d.is_current && d.can_receive_tabs)
                .map(|d| d.id.clone())
                .collect(),
        }
    }

    fn profile_for<'a>(&'a self, space: Option<&'a str>) -> Option<&'a str> {
        let live = |id: &&str| self.profiles.iter().any(|p| p == id);
        space
            .filter(live)
            .or_else(|| self.current_space.as_deref().filter(live))
            .or(self.default_profile.as_deref())
    }
}

struct Courier<'a> {
    engine: &'a mut SyncEngine,
    store: &'a Store,
    directory: OnceCell<Option<Directory>>,
    unavailable: bool,
}

impl Courier<'_> {
    fn directory(engine: &SyncEngine, store: &Store) -> Option<Directory> {
        match engine.cached_snapshot() {
            CachedSnapshot::Read(snapshot) => {
                Some(Directory::of(&snapshot.view, store.spaces().current))
            }
            CachedSnapshot::Missing | CachedSnapshot::Unreadable => None,
        }
    }

    fn hand_off(&mut self, key: &str, action: &OutboxAction) -> Handoff {
        if self.unavailable {
            return Handoff::Unavailable;
        }
        let Some(directory) = self
            .directory
            .get_or_init(|| Self::directory(self.engine, self.store))
        else {
            return Handoff::Unavailable;
        };
        let result = match action {
            OutboxAction::SendToMac {
                url,
                title,
                device_id,
                space_id,
            } => {
                let Some(profile) = directory.profile_for(space_id.as_deref()) else {
                    return Handoff::Refused;
                };
                if !directory.receivers.contains(device_id) || !fits_sync(url, title) {
                    return Handoff::Refused;
                }
                self.engine.send(url, title, device_id, profile, key)
            }
            OutboxAction::SaveBookmark {
                url,
                title,
                space_id,
            } => {
                let Some(profile) = directory.profile_for(space_id.as_deref()) else {
                    return Handoff::Refused;
                };
                if !fits_sync(url, title) {
                    return Handoff::Refused;
                }
                self.engine.add_bookmark(url, title, profile).map(|_| ())
            }
            OutboxAction::Open { .. } | OutboxAction::AddTab { .. } => {
                return Handoff::Unavailable;
            }
        };
        match result {
            Ok(()) => Handoff::Delivered,
            Err(SyncError::Refused) => Handoff::Refused,
            Err(_) => {
                self.unavailable = true;
                Handoff::Unavailable
            }
        }
    }
}

fn fits_sync(url: &str, title: &str) -> bool {
    checked_text(url, "url").is_ok() && checked_text(title, "title").is_ok()
}

fn drain(
    store: &Store,
    group: &Path,
    engine: Option<&mut SyncEngine>,
    now: i64,
) -> CoreResult<OutboxReport> {
    let drained = outbox::read_pending(group, now)?;
    let mut report = OutboxReport {
        set_aside: drained.set_aside,
        expired: drained.expired,
        ..OutboxReport::default()
    };
    let mut courier = engine.map(|engine| Courier {
        engine,
        store,
        directory: OnceCell::new(),
        unavailable: false,
    });
    for item in drained.items {
        if store.outbox_was_applied(&item.id)? {
            outbox::finish(group, &item.id)?;
            continue;
        }
        let shared = match item.action {
            OutboxAction::Open { url } => SharedTab {
                key: item.id.clone(),
                url,
                title: String::new(),
                space_id: None,
                selecting: true,
            },
            OutboxAction::AddTab {
                url,
                title,
                space_id,
            } => SharedTab {
                key: item.id.clone(),
                url,
                title,
                space_id,
                selecting: false,
            },
            action @ (OutboxAction::SendToMac { .. } | OutboxAction::SaveBookmark { .. }) => {
                let handoff = courier
                    .as_mut()
                    .map_or(Handoff::Unavailable, |c| c.hand_off(&item.id, &action));
                match handoff {
                    Handoff::Delivered => {
                        store.outbox_mark_applied(&item.id, now)?;
                        outbox::finish(group, &item.id)?;
                        report.delivered = report.delivered.saturating_add(1);
                    }
                    Handoff::Refused => {
                        outbox::finish(group, &item.id)?;
                        report.refused = report.refused.saturating_add(1);
                    }
                    Handoff::Unavailable => {
                        report.waiting = report.waiting.saturating_add(1);
                    }
                }
                continue;
            }
        };
        store.add_shared_tab(&shared, now)?;
        store.outbox_mark_applied(&item.id, now)?;
        outbox::finish(group, &item.id)?;
        report.applied = report.applied.saturating_add(1);
    }
    Ok(report)
}
