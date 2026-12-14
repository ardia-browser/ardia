use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_state::model::PageEngine;

use super::{
    Base, Merged, ProfileLedger, StorageChange, StorageItems, WebKitStoreBinding, WriteClaim,
    cap_bases, clear_epoch, cookie_reaches_host, covered_by, domain_of_key,
    foreign_engine_drm_removals, host_of_origin, merge_site_storage_detailed, save_now, save_soon,
    settled_base, with_ledger,
};
use crate::coordinator::AppCoordinator;

pub(super) struct StoragePlanInput<'a> {
    pub(super) to: PageEngine,
    pub(super) wins: bool,
    pub(super) domains: &'a [String],
    pub(super) origins: &'a [String],
    pub(super) source_storage: &'a BTreeMap<String, Option<StorageItems>>,
    pub(super) dest_storage: &'a BTreeMap<String, Option<StorageItems>>,
    pub(super) storage_bases: &'a BTreeMap<String, Base>,
    pub(super) replace_deleted: &'a BTreeMap<String, Base>,
    pub(super) webkit_grants: &'a HashMap<String, u64>,
    pub(super) divergent_cookies: &'a [String],
}

#[derive(Default)]
pub(super) struct DrmLedgerPlan {
    pub(super) webkit_scrub_state: Vec<(String, bool)>,
    pub(super) unresolved_origins: HashSet<String>,
    pub(super) retained_replace_deleted: Vec<(String, Base)>,
}

pub(super) struct StoragePlan {
    pub(super) checked_origins: Vec<String>,
    pub(super) revoked_origins: Vec<String>,
    pub(super) storage: BTreeMap<String, StorageChange>,
    pub(super) storage_merges: Vec<(String, Base, Merged<String>)>,
    pub(super) drm_plan: DrmLedgerPlan,
    pub(super) conflicts: u64,
    pub(super) held: u64,
    pub(super) skipped_media_storage: u64,
}

pub(super) fn plan_storage_carry(input: StoragePlanInput<'_>) -> StoragePlan {
    let (mut checked_origins, mut revoked_origins) = (Vec::new(), Vec::new());
    let mut storage = BTreeMap::new();
    let mut storage_merges = Vec::new();
    let mut webkit_scrub_state = Vec::new();
    let mut unresolved_origins = HashSet::new();
    let mut retained_replace_deleted = Vec::new();
    let (mut conflicts, mut held, mut skipped_media_storage) = (0, 0, 0);
    for origin in input.origins {
        let has_base = input
            .storage_bases
            .get(origin)
            .is_some_and(|base| !base.is_empty());
        let src = input.source_storage.get(origin);
        let dst = input.dest_storage.get(origin);
        let readable = matches!((src, dst), (Some(Some(_)), Some(Some(_))));
        let dest_failed = input.to == PageEngine::Webkit && matches!(dst, Some(None));
        let host = host_of_origin(origin);
        if input.to == PageEngine::Webkit && covered_by(&host, input.domains) {
            if input
                .divergent_cookies
                .iter()
                .any(|key| cookie_reaches_host(domain_of_key(key), &host))
            {
                revoked_origins.push(origin.clone());
            } else if !dest_failed && (readable || !has_base) {
                checked_origins.push(origin.clone());
            }
        }
        let (Some(Some(s)), Some(Some(d))) = (src, dst) else {
            if dest_failed {
                unresolved_origins.insert(origin.clone());
                webkit_scrub_state.push((origin.clone(), true));
            } else if input.to == PageEngine::Webkit
                && let Some(Some(d)) = dst
            {
                let has_foreign = append_dest_only_webkit_drm_scrub(
                    origin,
                    d,
                    input.storage_bases,
                    &mut storage,
                    &mut storage_merges,
                );
                webkit_scrub_state.push((origin.clone(), has_foreign));
            } else if input.to == PageEngine::Chromium
                && let Some(Some(s)) = src
            {
                let has_foreign = !foreign_engine_drm_removals(PageEngine::Webkit, s).is_empty();
                webkit_scrub_state.push((origin.clone(), has_foreign));
            }
            continue;
        };
        let before = input.storage_bases.get(origin).cloned().unwrap_or_default();
        let empty = Base::new();
        let suppressed = input.replace_deleted.get(origin).unwrap_or(&empty);
        let report = merge_site_storage_detailed(
            s,
            d,
            &before,
            suppressed,
            input.wins,
            input.to,
            input.webkit_grants.contains_key(origin),
        );
        retained_replace_deleted.push((origin.clone(), report.retained_replace_deleted));
        skipped_media_storage += report.skipped_source;
        conflicts += report.merged.conflicts;
        held += report.merged.held;
        if report.unresolved_dest_foreign {
            unresolved_origins.insert(origin.clone());
        }
        let has_foreign_webkit = if input.to == PageEngine::Webkit {
            !report.foreign_drops.is_empty()
                || !report.foreign_replacements.is_empty()
                || report.unresolved_dest_foreign
        } else {
            report.source_foreign_for_other
        };
        webkit_scrub_state.push((origin.clone(), has_foreign_webkit));
        let rep_keys: HashSet<&str> = report
            .foreign_replacements
            .iter()
            .map(|(k, _, _)| k.as_str())
            .collect();
        let drop_keys: HashSet<&str> = report
            .foreign_drops
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        let change = StorageChange {
            set: report
                .merged
                .put
                .iter()
                .filter(|(k, _)| !rep_keys.contains(k.as_str()))
                .cloned()
                .collect(),
            remove: report
                .merged
                .drop
                .iter()
                .filter(|(k, _)| !drop_keys.contains(k.as_str()))
                .map(|(k, _)| k.clone())
                .collect(),
            remove_if: report.foreign_drops,
            replace_if: report.foreign_replacements,
        };
        if !change.is_empty() {
            storage.insert(origin.clone(), change);
        }
        storage_merges.push((origin.clone(), before, report.merged));
    }
    StoragePlan {
        checked_origins,
        revoked_origins,
        storage,
        storage_merges,
        drm_plan: DrmLedgerPlan {
            webkit_scrub_state,
            unresolved_origins,
            retained_replace_deleted,
        },
        conflicts,
        held,
        skipped_media_storage,
    }
}

fn append_dest_only_webkit_drm_scrub(
    origin: &str,
    dest: &StorageItems,
    storage_bases: &BTreeMap<String, Base>,
    storage: &mut BTreeMap<String, StorageChange>,
    storage_merges: &mut Vec<(String, Base, Merged<String>)>,
) -> bool {
    let removals = foreign_engine_drm_removals(PageEngine::Webkit, dest);
    if removals.is_empty() {
        return false;
    }
    let before = storage_bases.get(origin).cloned().unwrap_or_default();
    let mut next_base = before.clone();
    for (key, _) in &removals {
        next_base.remove(key);
    }
    storage.insert(
        origin.to_owned(),
        StorageChange {
            remove_if: removals.clone(),
            ..StorageChange::default()
        },
    );
    storage_merges.push((
        origin.to_owned(),
        before,
        Merged {
            put: Vec::new(),
            drop: removals,
            divergent: Vec::new(),
            base: next_base,
            conflicts: 0,
            held: 0,
        },
    ));
    true
}

pub(super) struct StorageSettlement<'a> {
    pub(super) to: PageEngine,
    pub(super) plan: &'a DrmLedgerPlan,
    pub(super) storage: &'a BTreeMap<String, StorageChange>,
    pub(super) storage_merges: &'a [(String, Base, Merged<String>)],
    pub(super) landed: &'a HashSet<String>,
    pub(super) replace_missing: &'a BTreeMap<String, Base>,
    pub(super) replace_landed: &'a BTreeMap<String, Base>,
}

fn clear_replace_deleted_keys(profile: &mut ProfileLedger, origin: &str, keys: &Base) -> bool {
    let Some(entry) = profile.replace_deleted.get_mut(origin) else {
        return false;
    };
    let mut changed = false;
    for key in keys.keys() {
        changed |= entry.remove(key).is_some();
    }
    if entry.is_empty() {
        profile.replace_deleted.remove(origin);
    }
    changed
}

pub(super) fn settle_storage_ledger(profile: &mut ProfileLedger, s: &StorageSettlement<'_>) {
    for (o, before, merged) in s.storage_merges {
        let keys: Vec<String> = merged
            .put
            .iter()
            .map(|(k, _)| k.clone())
            .chain(merged.drop.iter().map(|(k, _)| k.clone()))
            .collect();
        let landed_here = !s.storage.contains_key(o) || s.landed.contains(o);
        let mut next = settled_base(before, &merged.base, &keys, landed_here);
        if !landed_here && let Some(replaced) = s.replace_landed.get(o) {
            next.extend(replaced.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        profile.storage.insert(o.clone(), next);
    }
    for (origin, has_foreign_webkit) in &s.plan.webkit_scrub_state {
        let keep = match s.to {
            PageEngine::Webkit => {
                *has_foreign_webkit
                    && (!s.landed.contains(origin) || s.plan.unresolved_origins.contains(origin))
            }
            PageEngine::Chromium => *has_foreign_webkit,
        };
        if keep {
            profile.pending_webkit_scrub.insert(origin.clone());
        } else {
            profile.pending_webkit_scrub.remove(origin);
        }
    }
    for (origin, retained) in &s.plan.retained_replace_deleted {
        if !s.storage.contains_key(origin) || s.landed.contains(origin) {
            if retained.is_empty() {
                profile.replace_deleted.remove(origin);
            } else {
                profile
                    .replace_deleted
                    .insert(origin.clone(), retained.clone());
            }
        }
    }
    for (origin, replaced) in s.replace_landed {
        clear_replace_deleted_keys(profile, origin, replaced);
    }
    for (origin, missing) in s.replace_missing {
        profile
            .replace_deleted
            .entry(origin.clone())
            .or_default()
            .extend(missing.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
}

pub(super) fn record_media_storage_counts(skipped_media_storage: u64, foreign_drm_removed: u64) {
    if skipped_media_storage > 0 {
        ardia_telemetry::counts::add(
            "site_data_engine_media_storage_skipped",
            skipped_media_storage,
        );
    }
    if foreign_drm_removed > 0 {
        ardia_telemetry::counts::add("site_data_foreign_drm_storage_removed", foreign_drm_removed);
    }
}

pub(super) struct PendingScrubOnDrop {
    app: Arc<AppCoordinator>,
    binding: WebKitStoreBinding,
    data_dir: Option<PathBuf>,
    origins: Vec<String>,
}

impl PendingScrubOnDrop {
    pub(super) fn from_state(
        app: Arc<AppCoordinator>,
        binding: WebKitStoreBinding,
        data_dir: Option<PathBuf>,
        webkit_scrub_state: &[(String, bool)],
    ) -> Self {
        let origins = webkit_scrub_state
            .iter()
            .filter(|(_, has)| *has)
            .map(|(origin, _)| origin.clone())
            .collect();
        Self::from_origins(app, binding, data_dir, origins)
    }

    pub(super) fn from_origins(
        app: Arc<AppCoordinator>,
        binding: WebKitStoreBinding,
        data_dir: Option<PathBuf>,
        origins: Vec<String>,
    ) -> Self {
        Self {
            app,
            binding,
            data_dir,
            origins,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.origins.clear();
    }
}

impl Drop for PendingScrubOnDrop {
    fn drop(&mut self) {
        if !self.origins.is_empty() {
            self.app.note_pending_webkit_scrub(
                &self.binding,
                self.data_dir.as_deref(),
                &self.origins,
            );
        }
    }
}

impl AppCoordinator {
    pub(super) fn record_expired_drm_observations(
        &self,
        binding: &WebKitStoreBinding,
        data_dir: Option<&Path>,
        outcome: &StorageSettlement<'_>,
        claim: WriteClaim,
    ) {
        if clear_epoch(&binding.store) != binding.epoch || !binding.store_is_current(self) {
            return;
        }
        let has_missing = !outcome.replace_missing.is_empty();
        let has_replaced = !outcome.replace_landed.is_empty();
        let landed_removals: Vec<(&String, &StorageChange)> = if outcome.to == PageEngine::Webkit {
            outcome
                .storage
                .iter()
                .filter(|(o, ch)| !ch.remove_if.is_empty() && outcome.landed.contains(*o))
                .collect()
        } else {
            Vec::new()
        };
        let cleared_pending: Vec<&String> = if outcome.to == PageEngine::Webkit {
            outcome
                .plan
                .webkit_scrub_state
                .iter()
                .filter_map(|(o, has)| {
                    ((!*has || outcome.landed.contains(o))
                        && !outcome.plan.unresolved_origins.contains(o))
                    .then_some(o)
                })
                .collect()
        } else {
            Vec::new()
        };
        let pending_origins: Vec<&String> = outcome
            .plan
            .webkit_scrub_state
            .iter()
            .filter_map(|(o, has)| {
                (*has
                    && (outcome.to == PageEngine::Chromium
                        || !outcome.landed.contains(o)
                        || outcome.plan.unresolved_origins.contains(o)))
                .then_some(o)
            })
            .collect();
        if !has_missing
            && !has_replaced
            && pending_origins.is_empty()
            && landed_removals.is_empty()
            && cleared_pending.is_empty()
        {
            return;
        }
        let changed = with_ledger(data_dir, |ledger| {
            let p = ledger.entry(binding.store.clone()).or_default();
            let mut dirty = false;
            for (origin, replaced) in outcome.replace_landed {
                let entry = p.storage.entry(origin.clone()).or_default();
                for (k, v) in replaced {
                    if entry.insert(k.clone(), v.clone()).as_ref() != Some(v) {
                        dirty = true;
                    }
                }
                dirty |= clear_replace_deleted_keys(p, origin, replaced);
            }
            for (origin, missing) in outcome.replace_missing {
                let entry = p.replace_deleted.entry(origin.clone()).or_default();
                for (k, v) in missing {
                    if entry.insert(k.clone(), v.clone()).as_ref() != Some(v) {
                        dirty = true;
                    }
                }
            }
            for (origin, change) in &landed_removals {
                if let Some(saved) = p.storage.get_mut(*origin) {
                    for (key, _) in &change.remove_if {
                        dirty |= saved.remove(key).is_some();
                    }
                    if saved.is_empty() {
                        p.storage.remove(*origin);
                    }
                }
            }
            for origin in &cleared_pending {
                dirty |= p.pending_webkit_scrub.remove(*origin);
            }
            for origin in pending_origins {
                dirty |= p.pending_webkit_scrub.insert(origin.clone());
            }
            if dirty {
                cap_bases(p);
            }
            dirty
        });
        std::mem::drop(claim);
        if changed {
            if has_missing
                || has_replaced
                || !landed_removals.is_empty()
                || !cleared_pending.is_empty()
            {
                save_now();
            } else {
                save_soon();
            }
        }
    }

    pub(super) fn note_pending_webkit_scrub(
        &self,
        binding: &WebKitStoreBinding,
        data_dir: Option<&Path>,
        origins: &[String],
    ) {
        if origins.is_empty()
            || clear_epoch(&binding.store) != binding.epoch
            || !binding.store_is_current(self)
        {
            return;
        }
        let dirty = with_ledger(data_dir, |ledger| {
            let p = ledger.entry(binding.store.clone()).or_default();
            let mut added = false;
            for origin in origins {
                added |= p.pending_webkit_scrub.insert(origin.clone());
            }
            if added {
                cap_bases(p);
            }
            added
        });
        if dirty {
            save_soon();
        }
    }

    pub(super) fn note_pending_webkit_scrub_state(
        &self,
        binding: &WebKitStoreBinding,
        data_dir: Option<&Path>,
        webkit_scrub_state: &[(String, bool)],
    ) {
        let origins: Vec<String> = webkit_scrub_state
            .iter()
            .filter(|(_, has)| *has)
            .map(|(origin, _)| origin.clone())
            .collect();
        self.note_pending_webkit_scrub(binding, data_dir, &origins);
    }
}
