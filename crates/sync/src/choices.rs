use std::path::Path;
use std::sync::Arc;

use state::ProfileId;

pub struct ChoiceAck(Option<Box<dyn FnOnce(bool) + Send>>);

impl ChoiceAck {
    pub fn new(reply: impl FnOnce(bool) + Send + 'static) -> Self {
        Self(Some(Box::new(reply)))
    }

    pub fn answer(mut self, landed: bool) {
        if let Some(reply) = self.0.take() {
            reply(landed);
        }
    }
}

impl Drop for ChoiceAck {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(false);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncChoice {
    Type(String, bool),
    Profile(ProfileId, bool),
    OpenTabs(ProfileId, bool),
    ClosedTabs(Vec<(ProfileId, String)>),
    Stop,
}

fn record_closes(doc: &mut state::sync::SyncDoc, closes: &[(ProfileId, String)]) -> bool {
    if !doc.enabled || !doc.types.get("tabs").copied().unwrap_or(false) {
        return false;
    }
    let linked: Vec<_> = closes
        .iter()
        .filter(|(profile, _)| {
            doc.profiles
                .get(profile.as_str())
                .is_some_and(|link| link.enabled)
        })
        .cloned()
        .collect();
    super::adapters::tabs::record_open_tab_closes(doc, &linked)
}

impl super::SyncEngine {
    pub fn record_startup_closes(self: &Arc<Self>, closes: Vec<(ProfileId, String)>) {
        if !self.setting_edits.lock().draining {
            record_closes(&mut self.doc.lock(), &closes);
            return;
        }
        self.queue_setting_edit(
            |_| {},
            move |engine, _| {
                record_closes(&mut engine.doc.lock(), &closes);
                true
            },
            None,
        );
    }
}

pub struct WriteChoices {
    pub landed: Vec<bool>,
    pub ok: bool,
    pub unretried_error: bool,
    pub processed: usize,
}

#[cfg(test)]
pub(super) fn write_choices_on(
    browser: &Arc<state::BrowserStore>,
    key_store: Arc<dyn super::keys::KeyStore>,
    fs: Arc<dyn super::store::Durable>,
    data_dir: &Path,
    choices: &[SyncChoice],
    closing: bool,
) -> bool {
    write_choices_each(browser, key_store, fs, data_dir, choices, closing).ok
}

pub fn write_choices_each(
    browser: &Arc<state::BrowserStore>,
    key_store: Arc<dyn super::keys::KeyStore>,
    fs: Arc<dyn super::store::Durable>,
    data_dir: &Path,
    choices: &[SyncChoice],
    closing: bool,
) -> WriteChoices {
    use super::store::{self, Txn};
    let mut landed = vec![false; choices.len()];
    let outside = super::outside::EngineOutside::new(
        super::host::SyncHost::detached(browser.clone()),
        key_store,
        Arc::new(super::keys::KeyState::default()),
        super::vault::ubiquity(),
        data_dir,
    );
    let key_for = |_: &str| None;
    let handle = match store::migrate::open(data_dir, fs.clone(), &key_for) {
        Ok(handle) => handle,
        Err(problem) => {
            log::warn!("[sync] a sync choice wasn't saved: {problem}");
            return WriteChoices {
                landed,
                ok: false,
                unretried_error: false,
                processed: 0,
            };
        }
    };
    let mut saved = Ok(());
    let mut unretried_error = false;
    let mut processed = 0usize;
    let mut committed = 0usize;
    for (at, choice) in choices.iter().enumerate() {
        let held = handle.lock();
        let waiting = match store::migrate::still_deferred(fs.as_ref(), data_dir) {
            Ok(waiting) => waiting,
            Err(problem) => {
                saved = Err(format!("sync.json couldn't be checked: {problem}"));
                break;
            }
        };
        if waiting {
            let written = match choice {
                SyncChoice::Stop => {
                    drop(held);
                    write_unmigrated(&handle, data_dir, fs.as_ref(), choice)
                }
                _ => write_unmigrated(&handle, data_dir, fs.as_ref(), choice),
            };
            match written {
                Ok(Unmigrated::Saved) => {
                    landed[at] = true;
                    processed = at + 1;
                    committed += 1;
                }
                Ok(Unmigrated::Unconfirmed(problem)) => {
                    landed[at] = true;
                    processed = at + 1;
                    committed += 1;
                    unretried_error = true;
                    saved = Err(problem);
                    break;
                }
                Ok(Unmigrated::DoesntApply) => {
                    processed = at + 1;
                }
                Err(problem) => {
                    saved = Err(problem);
                    break;
                }
            }
            continue;
        }
        drop(held);
        let mut sync = handle.lock();
        let base = sync.head().id;
        let mut doc = (*sync.head().doc).clone();
        let step = match choice {
            SyncChoice::Type(data_type, on) => {
                doc.types.insert(data_type.clone(), *on);
                sync.commit(
                    base,
                    Txn {
                        doc: Some(doc),
                        ..Txn::default()
                    },
                )
            }
            SyncChoice::Profile(profile, on) => {
                if !crate::profile_sync::mark_profile_synced(&mut doc, profile, *on) {
                    processed = at + 1;
                    continue;
                }
                sync.commit(
                    base,
                    Txn {
                        doc: Some(doc),
                        ..Txn::default()
                    },
                )
            }
            SyncChoice::OpenTabs(profile, on) => {
                if !doc.profiles.contains_key(profile.as_str()) {
                    processed = at + 1;
                    continue;
                }
                crate::profile_sync::mark_open_tabs_synced(&mut doc, profile, *on);
                sync.commit(
                    base,
                    Txn {
                        doc: Some(doc),
                        ..Txn::default()
                    },
                )
            }
            SyncChoice::ClosedTabs(closes) => {
                if !record_closes(&mut doc, closes) {
                    processed = at + 1;
                    continue;
                }
                sync.commit(
                    base,
                    Txn {
                        doc: Some(doc),
                        ..Txn::default()
                    },
                )
            }
            SyncChoice::Stop if !doc.enabled => Ok(base),
            SyncChoice::Stop => {
                let mut off = state::sync::SyncDoc {
                    folder: doc.folder.take(),
                    types: std::mem::take(&mut doc.types),
                    ..state::sync::SyncDoc::default()
                };
                super::commits::carry_legacy_markers(&doc, &mut off);
                sync.stop(base, off, None)
            }
        };
        {
            let now = sync.head().doc.clone();
            match now.enabled {
                true => outside.using(now.device_id.as_deref(), now.folder.as_deref()),
                false => outside.using(None, None),
            }
        }
        sync.run_effects(&outside, false);
        landed[at] = matches!(step, Ok(_) | Err(super::store::CommitError::Unsynced(_)));
        if landed[at] {
            processed = at + 1;
            committed += 1;
        }
        if let Err(problem) = step {
            if matches!(problem, super::store::CommitError::Unsynced(_)) {
                unretried_error = true;
            }
            saved = Err(problem.to_string());
            break;
        }
    }
    if let Err(problem) = handle.lock().flush_acks() {
        log::warn!("[sync] a finished sync step wasn't recorded: {problem}");
        unretried_error = true;
        if saved.is_ok() {
            saved = Err(problem.to_string());
        }
    }
    if closing {
        handle.lock().close();
    }
    match &saved {
        Ok(()) if committed > 0 => {
            telemetry::counts::add("sync_choices_saved_at_quit", committed as u64)
        }
        Ok(()) => {}
        Err(problem) => log::warn!("[sync] a sync choice wasn't saved: {problem}"),
    }
    WriteChoices {
        landed,
        ok: saved.is_ok(),
        unretried_error,
        processed,
    }
}

enum Unmigrated {
    Saved,
    Unconfirmed(String),
    DoesntApply,
}

fn write_unmigrated(
    handle: &super::store::StoreHandle,
    data_dir: &Path,
    fs: &dyn super::store::Durable,
    choice: &SyncChoice,
) -> Result<Unmigrated, String> {
    let before = super::store::migrate::waiting_legacy_doc(fs, data_dir)?;
    if let SyncChoice::Profile(profile, _) | SyncChoice::OpenTabs(profile, _) = choice
        && !before.profiles.contains_key(profile.as_str())
    {
        super::store::migrate::check_absent_legacy_profile(fs, data_dir, profile.as_str())?;
        return Ok(Unmigrated::DoesntApply);
    }
    let mut doc = before.clone();
    match choice {
        SyncChoice::Type(data_type, on) => {
            doc.types.insert(data_type.clone(), *on);
        }
        SyncChoice::Profile(profile, on) => {
            crate::profile_sync::mark_profile_synced(&mut doc, profile, *on);
        }
        SyncChoice::OpenTabs(profile, on) => {
            crate::profile_sync::mark_open_tabs_synced(&mut doc, profile, *on);
        }
        SyncChoice::ClosedTabs(closes) => {
            if !record_closes(&mut doc, closes) {
                return Ok(Unmigrated::DoesntApply);
            }
        }
        SyncChoice::Stop => {
            let off = state::sync::SyncDoc {
                folder: doc.folder.take(),
                types: std::mem::take(&mut doc.types),
                ..state::sync::SyncDoc::default()
            };
            return match super::store::migrate::stop_unmigrated(handle, data_dir, fs, off, None) {
                Ok(_) => Ok(Unmigrated::Saved),
                Err(super::store::CommitError::Unsynced(problem)) => {
                    Ok(Unmigrated::Unconfirmed(problem))
                }
                Err(problem) => Err(problem.to_string()),
            };
        }
    }
    super::store::migrate::patch_legacy_doc(fs, data_dir, &before, &doc).map(|_| Unmigrated::Saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use state::sync::{ProfileLink, SyncDoc};

    #[test]
    fn only_tabs_in_an_enabled_sync_scope_can_be_closed_during_startup() {
        for enabled in [false, true] {
            for tabs in [false, true] {
                for linked in [None, Some(false), Some(true)] {
                    for pending in [false, true] {
                        let mut doc = SyncDoc {
                            enabled,
                            ..SyncDoc::default()
                        };
                        doc.types.insert("tabs".into(), tabs);
                        if let Some(on) = linked {
                            doc.profiles.insert(
                                "first".into(),
                                ProfileLink {
                                    sync_id: "one".into(),
                                    enabled: on,
                                    extra: Default::default(),
                                },
                            );
                        }
                        let scope = crate::profile_scope("one");
                        let outside = crate::profile_scope("other");
                        let mut saved = json!({&outside:["keep"]});
                        if pending {
                            saved[&scope] = json!(["old"]);
                        }
                        doc.extra.insert("tabCloses".into(), saved.clone());
                        let closes = [
                            (ProfileId::new("first"), "new".to_owned()),
                            (ProfileId::new("missing"), "keep".to_owned()),
                        ];
                        let allowed = enabled && tabs && linked == Some(true);
                        assert_eq!(record_closes(&mut doc, &closes), allowed);
                        assert!(!record_closes(&mut doc, &closes));
                        if allowed {
                            saved[&scope] = if pending {
                                json!(["old", "new"])
                            } else {
                                json!(["new"])
                            };
                        }
                        assert_eq!(doc.extra["tabCloses"], saved);
                    }
                }
            }
        }
    }

    #[test]
    fn a_startup_close_obeys_earlier_settings_even_without_a_settings_thread() {
        use crate::tests::{mac, pstr, tmp};

        let folder = tmp();
        let local = mac("Only");
        let engine = &local.engine;
        engine.turn_on(&pstr(folder.path())).unwrap();
        local.cycles(1);
        let profile = local.store.snapshot().last_active_profile();
        let scope = crate::profile_scope(&engine.doc.lock().profiles[profile.as_str()].sync_id);
        engine.hooks.lock().settings_thread_refused = true;
        engine.queue_type_synced("tabs", false);
        engine.record_startup_closes(vec![(profile.clone(), "disabled".into())]);
        engine.queue_type_synced("tabs", true);
        engine.record_startup_closes(vec![(profile, "enabled".into())]);
        engine.drain_edits_without_thread();
        assert_eq!(
            engine.doc.lock().extra["tabCloses"][&scope],
            json!(["enabled"])
        );
        assert!(engine.shutdown());
    }
}
