use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ardia_engine::{BrowserEngine, Services};
use ardia_state::model::PageEngine;
use serde_json::{Value, json};

use super::drm_isolation::{PendingScrubOnDrop, record_media_storage_counts};
use super::{
    Base, CarryClaim, CarryMutation, ChromiumDeletionProof, LaneTurn, Merged, SettleMutation,
    StillWanted, StorageChange, StorageItems, WebKitStoreBinding, cap_bases, claim_write,
    clear_epoch, enter_storage_write_lane, foreign_engine_drm_removals, restore_base_key, save_now,
    save_soon, with_ledger, write_allowed,
};
use crate::coordinator::AppCoordinator;
use crate::webkit::telemetry::{self, SiteDataCarry, SiteDataSkip};

pub(super) struct WebKitScrub {
    pub(super) turn: LaneTurn,
    pub(super) carrying: Rc<CarryClaim>,
    pub(super) binding: WebKitStoreBinding,
    pub(super) data_dir: Option<PathBuf>,
    pub(super) domains: Vec<String>,
    pub(super) origins: Vec<String>,
    pub(super) wanted: StillWanted,
}

pub(super) struct ChromiumStorageWrite<'a> {
    pub(super) engine: &'a dyn BrowserEngine,
    pub(super) dir: &'a str,
    pub(super) profile: &'a str,
    pub(super) storage: &'a mut BTreeMap<String, StorageChange>,
    pub(super) storage_merges: &'a mut [(String, Base, Merged<String>)],
    pub(super) chromium_deletions: Option<&'a ChromiumDeletionProof>,
    pub(super) write: &'a CarryMutation,
}

fn settle_webkit_only_scrub_ledger(
    data_dir: Option<&std::path::Path>,
    store: &str,
    clean_origins: &[String],
    failed_origins: &[String],
    changes: &BTreeMap<String, StorageChange>,
    landed: &HashSet<String>,
) -> bool {
    with_ledger(data_dir, |ledger| {
        let p = ledger.entry(store.to_owned()).or_default();
        let mut changed = false;
        for origin in clean_origins {
            changed |= p.pending_webkit_scrub.remove(origin);
        }
        for origin in failed_origins {
            changed |= p.pending_webkit_scrub.insert(origin.clone());
        }
        for (origin, change) in changes {
            if landed.contains(origin) {
                if let Some(saved) = p.storage.get_mut(origin) {
                    for (key, _) in &change.remove_if {
                        changed |= saved.remove(key).is_some();
                    }
                    if saved.is_empty() {
                        p.storage.remove(origin);
                    }
                }
                changed |= p.pending_webkit_scrub.remove(origin);
            } else {
                changed |= p.pending_webkit_scrub.insert(origin.clone());
            }
        }
        if changed {
            cap_bases(p);
        }
        changed
    })
}

impl AppCoordinator {
    pub(super) async fn write_chromium_storage(
        &self,
        ctx: ChromiumStorageWrite<'_>,
        allowed: impl Fn() -> bool,
    ) -> (u64, HashSet<String>) {
        let (mut stored, mut landed) = (0, HashSet::new());
        for (origin, change) in ctx.storage.iter_mut() {
            let _turn = if change.remove.is_empty() {
                None
            } else {
                Some(enter_storage_write_lane(ctx.profile, origin).await)
            };
            if !allowed() {
                break;
            }
            if let Some(proof) = ctx.chromium_deletions
                && !change.remove.is_empty()
                && proof.read.storage.get(origin).is_none_or(|grant| {
                    self.webkit_origins_with_checked_data(ctx.profile)
                        .get(origin)
                        != Some(grant)
                })
            {
                change.remove.clear();
                if let Some((_, before, merged)) = ctx
                    .storage_merges
                    .iter_mut()
                    .find(|(key, _, _)| key == origin)
                {
                    for (key, _) in merged.drop.drain(..) {
                        restore_base_key(before, &mut merged.base, &key);
                    }
                }
            }
            if change.set.is_empty() && change.remove.is_empty() {
                landed.insert(origin.clone());
                continue;
            }
            let wanted = (change.set.len() + change.remove.len()) as u64;
            let set = Value::Array(change.set.iter().map(|(k, v)| json!([k, v])).collect());
            ctx.write.submitted.set(true);
            let reply = Services::new(ctx.engine, ctx.dir)
                .sites()
                .write_storage(origin, set, &change.remove)
                .await
                .ok();
            let stopped = reply
                .as_ref()
                .and_then(|v| v.get("stoppedByClear").and_then(Value::as_bool))
                == Some(true);
            let written = reply
                .and_then(|v| v.get("written").and_then(Value::as_u64))
                .unwrap_or(0);
            stored += written;
            if stopped {
                ardia_telemetry::counts::count("site_data_writes_stopped_by_engine_clear");
                break;
            }
            if written >= wanted {
                landed.insert(origin.clone());
            }
        }
        (stored, landed)
    }

    pub(super) async fn scrub_webkit_foreign_drm_storage(
        self: &Arc<Self>,
        scrub: WebKitScrub,
        webkit_storage: &BTreeMap<String, Option<StorageItems>>,
    ) -> SiteDataCarry {
        telemetry::note_site_data_skip(SiteDataSkip::ChromiumUnreadable);
        let mut changes = BTreeMap::new();
        let mut clean_origins = Vec::new();
        let mut failed_origins = Vec::new();
        for origin in &scrub.origins {
            match webkit_storage.get(origin) {
                Some(Some(items)) => {
                    let remove_if = foreign_engine_drm_removals(PageEngine::Webkit, items);
                    if remove_if.is_empty() {
                        clean_origins.push(origin.clone());
                    } else {
                        changes.insert(
                            origin.clone(),
                            StorageChange {
                                remove_if,
                                ..StorageChange::default()
                            },
                        );
                    }
                }
                Some(None) => failed_origins.push(origin.clone()),
                None => {}
            }
        }
        if changes.is_empty() {
            if (!clean_origins.is_empty() || !failed_origins.is_empty())
                && clear_epoch(&scrub.binding.store) == scrub.binding.epoch
                && scrub.binding.store_is_current(self)
                && settle_webkit_only_scrub_ledger(
                    scrub.data_dir.as_deref(),
                    &scrub.binding.store,
                    &clean_origins,
                    &failed_origins,
                    &changes,
                    &HashSet::new(),
                )
            {
                save_soon();
            }
            return SiteDataCarry::default();
        }
        let scrub_origins: Vec<String> = changes.keys().chain(&failed_origins).cloned().collect();
        if !(scrub.wanted)() {
            self.note_pending_webkit_scrub(
                &scrub.binding,
                scrub.data_dir.as_deref(),
                &scrub_origins,
            );
            return SiteDataCarry::default();
        }
        let (profile, epoch) = (scrub.binding.store.as_str(), scrub.binding.epoch);
        let Some(claim) = claim_write(profile, epoch) else {
            ardia_telemetry::counts::count("site_data_carries_dropped_by_clear");
            return SiteDataCarry::default();
        };
        let write = CarryMutation::new(profile, scrub.domains, scrub.origins);
        let (app, binding, data_dir, wanted) = (
            Arc::clone(self),
            scrub.binding,
            scrub.data_dir,
            scrub.wanted,
        );
        let write_ref = write.clone();
        self.note_pending_webkit_scrub(&binding, data_dir.as_deref(), &scrub_origins);
        let mut pending_scrub = PendingScrubOnDrop::from_origins(
            app.clone(),
            binding.clone(),
            data_dir.clone(),
            scrub_origins,
        );
        self.spawn_carry_write(scrub.turn, scrub.carrying, write, async move {
            let _settle = SettleMutation(write_ref.clone());
            if !write_allowed(&binding.store, binding.epoch) {
                pending_scrub.disarm();
                std::mem::drop(claim);
                ardia_telemetry::counts::count("site_data_carries_dropped_by_clear");
                return SiteDataCarry::default();
            }
            if write_ref.expired.get() || !wanted() {
                return SiteDataCarry::default();
            }
            let mutation = write_ref.clone();
            let submitted = Rc::new(move || mutation.submitted.set(true));
            let expired_check = write_ref.clone();
            let still_live: StillWanted = Rc::new(move || !expired_check.expired.get() && wanted());
            let Some(written) = Self::write_webkit(
                &binding.store,
                binding.epoch,
                Vec::new(),
                Vec::new(),
                changes.clone(),
                Some(still_live),
                submitted,
            )
            .await
            else {
                telemetry::note_site_data_skip(SiteDataSkip::Failure);
                return SiteDataCarry::default();
            };
            let carry = SiteDataCarry {
                storage: written.storage,
                ..SiteDataCarry::default()
            };
            if clear_epoch(&binding.store) != binding.epoch {
                pending_scrub.disarm();
                std::mem::drop(claim);
                ardia_telemetry::counts::count("site_data_carries_dropped_by_clear");
                return carry;
            }
            pending_scrub.disarm();
            if !binding.store_is_current(&app) {
                return carry;
            }
            let dirty = settle_webkit_only_scrub_ledger(
                data_dir.as_deref(),
                &binding.store,
                &clean_origins,
                &failed_origins,
                &changes,
                &written.storage_origins,
            );
            record_media_storage_counts(0, written.foreign_drm_removed);
            std::mem::drop(claim);
            if dirty || !write_ref.expired.get() {
                save_now();
            }
            if !write_ref.expired.get() {
                telemetry::note_site_data_carry(PageEngine::Webkit, carry);
            }
            carry
        })
        .await
        .unwrap_or_default()
    }
}
