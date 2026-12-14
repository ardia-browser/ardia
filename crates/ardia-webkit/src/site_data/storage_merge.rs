use std::collections::{BTreeMap, BTreeSet, HashSet};

use ardia_state::model::PageEngine;

use super::media_storage::{classify, is_engine_media_storage, is_foreign_engine_drm_storage};
use super::{
    Base, Merged, ProfileLedger, StorageChange, StorageItems, merge_into, other,
    storage_fingerprint,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageWriteResult {
    pub satisfied: u64,
    pub applied: u64,
    pub foreign_removed: u64,
    pub replace_missing: Vec<String>,
    pub replace_landed: Vec<String>,
}

pub fn ledger_origin_keys(profile: &ProfileLedger) -> BTreeSet<String> {
    profile
        .storage
        .keys()
        .chain(profile.pending_webkit_scrub.iter())
        .chain(profile.replace_deleted.keys())
        .cloned()
        .collect()
}

pub(super) fn storage_cap_origin_keys(profile: &ProfileLedger) -> BTreeSet<String> {
    profile
        .storage
        .keys()
        .chain(profile.pending_webkit_scrub.iter())
        .cloned()
        .collect()
}

pub(super) fn clear_storage_cap_origin(profile: &mut ProfileLedger, origin: &str) {
    profile.storage.remove(origin);
    profile.pending_webkit_scrub.remove(origin);
}

pub(super) fn cap_replace_deleted(profile: &mut ProfileLedger, max_origins: usize) {
    if profile.replace_deleted.len() <= max_origins {
        return;
    }
    let mut ranked: Vec<(f64, String)> = profile
        .replace_deleted
        .keys()
        .map(|origin| {
            let host = super::host_of_origin(origin);
            let ts = profile
                .sites
                .iter()
                .filter(|(site, entry)| {
                    entry.origins.iter().any(|o| o == origin)
                        || super::cookie_reaches_host(site, &host)
                })
                .map(|(_, entry)| {
                    entry
                        .at
                        .chromium
                        .unwrap_or(0.0)
                        .max(entry.at.webkit.unwrap_or(0.0))
                })
                .fold(0.0_f64, f64::max);
            (ts, origin.clone())
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, origin) in ranked
        .into_iter()
        .take(profile.replace_deleted.len() - max_origins)
    {
        profile.replace_deleted.remove(&origin);
    }
}

pub fn retain_ledger_origins(
    profile: &mut ProfileLedger,
    mut keep: impl FnMut(&str) -> bool,
) -> bool {
    let before = (
        profile.storage.len(),
        profile.pending_webkit_scrub.len(),
        profile.replace_deleted.len(),
    );
    profile.storage.retain(|origin, _| keep(origin));
    profile.pending_webkit_scrub.retain(|origin| keep(origin));
    profile.replace_deleted.retain(|origin, _| keep(origin));
    before
        != (
            profile.storage.len(),
            profile.pending_webkit_scrub.len(),
            profile.replace_deleted.len(),
        )
}

impl StorageChange {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
            && self.remove.is_empty()
            && self.remove_if.is_empty()
            && self.replace_if.is_empty()
    }

    pub fn wanted_count(&self) -> u64 {
        (self.set.len() + self.remove.len() + self.remove_if.len() + self.replace_if.len()) as u64
    }
}

pub fn storage_map(items: &StorageItems) -> BTreeMap<String, String> {
    items.iter().cloned().collect()
}

pub fn dedup_storage_entries(items: &StorageItems) -> (BTreeMap<String, String>, HashSet<String>) {
    let mut unique = BTreeMap::new();
    let mut ambiguous = HashSet::new();
    for (key, value) in items {
        if ambiguous.contains(key) {
            continue;
        }
        match unique.get(key) {
            None => {
                unique.insert(key.clone(), value.clone());
            }
            Some(existing) if existing == value => {}
            Some(_) => {
                unique.remove(key);
                ambiguous.insert(key.clone());
            }
        }
    }
    (unique, ambiguous)
}

pub fn foreign_engine_drm_removals(engine: PageEngine, items: &StorageItems) -> StorageItems {
    let (unique, _) = dedup_storage_entries(items);
    unique
        .into_iter()
        .filter(|(k, v)| is_foreign_engine_drm_storage(engine, k, v))
        .collect()
}

pub struct StorageMergeReport {
    pub merged: Merged<String>,
    pub foreign_drops: StorageItems,
    pub foreign_replacements: Vec<(String, String, String)>,
    pub retained_replace_deleted: Base,
    pub skipped_source: u64,
    pub source_foreign_for_other: bool,
    pub unresolved_dest_foreign: bool,
}

pub fn merge_site_storage_detailed(
    source: &StorageItems,
    dest: &StorageItems,
    base: &Base,
    suppressed_replace: &Base,
    wins: bool,
    to: PageEngine,
    webkit_can_drop: bool,
) -> StorageMergeReport {
    let (source_unique, source_ambiguous) = dedup_storage_entries(source);
    let (dest_unique, dest_ambiguous) = dedup_storage_entries(dest);
    let mut source_map = storage_map(source);
    let mut dest_map = storage_map(dest);
    let mut skipped = HashSet::new();
    let mut source_media = HashSet::new();
    let mut skipped_source = 0;
    let mut source_foreign_for_other = false;
    let from = other(to);
    for (k, v) in &source_unique {
        let signals = classify(k, v);
        if signals.is_engine_media_storage() {
            skipped.insert(k.clone());
            source_media.insert(k.as_str());
            skipped_source += 1;
            if signals.is_foreign_to(from) {
                source_foreign_for_other = true;
            }
        }
    }
    if !source_ambiguous.is_empty() || !dest_ambiguous.is_empty() {
        for (k, v) in source.iter().chain(dest.iter()) {
            if (source_ambiguous.contains(k) || dest_ambiguous.contains(k))
                && !skipped.contains(k)
                && is_engine_media_storage(k, v)
            {
                skipped.insert(k.clone());
            }
        }
    }
    let mut foreign_drops = Vec::new();
    let mut foreign_replacements = Vec::new();
    let mut dest_media = HashSet::new();
    let mut unresolved_dest_foreign = false;
    for (k, v) in &dest_unique {
        let signals = classify(k, v);
        if signals.is_engine_media_storage() {
            dest_media.insert(k.as_str());
        }
        if skipped.contains(k) {
            if to == PageEngine::Webkit && !dest_ambiguous.contains(k) && signals.is_foreign_to(to)
            {
                if source_ambiguous.contains(k) {
                    unresolved_dest_foreign = true;
                } else {
                    foreign_drops.push((k.clone(), v.clone()));
                }
            }
            continue;
        }
        if !signals.is_engine_media_storage() {
            continue;
        }
        let source_ordinary = source_unique
            .get(k)
            .filter(|_| !source_media.contains(k.as_str()));
        match source_ordinary {
            None => {
                skipped.insert(k.clone());
                if to == PageEngine::Webkit && signals.is_foreign_to(to) {
                    foreign_drops.push((k.clone(), v.clone()));
                }
            }
            Some(source_val) => {
                if to == PageEngine::Webkit && signals.is_foreign_to(to) {
                    skipped.insert(k.clone());
                    if suppressed_replace
                        .get(k)
                        .is_some_and(|fp| *fp == storage_fingerprint(source_val))
                    {
                        foreign_drops.push((k.clone(), v.clone()));
                    } else {
                        foreign_replacements.push((k.clone(), v.clone(), source_val.clone()));
                    }
                }
            }
        }
    }
    let mut retained_replace_deleted = Base::new();
    for (k, suppressed_fp) in suppressed_replace {
        match to {
            PageEngine::Webkit => {
                let source_still_suppressed = source_ambiguous.contains(k)
                    || (!source_media.contains(k.as_str())
                        && source_unique
                            .get(k)
                            .is_some_and(|v| storage_fingerprint(v) == *suppressed_fp));
                let dest_absent_or_media =
                    !dest_unique.contains_key(k) || dest_media.contains(k.as_str());
                if dest_absent_or_media && source_still_suppressed {
                    skipped.insert(k.clone());
                    retained_replace_deleted.insert(k.clone(), suppressed_fp.clone());
                }
            }
            PageEngine::Chromium => {
                let dest_still_suppressed = dest_ambiguous.contains(k)
                    || dest_unique
                        .get(k)
                        .is_some_and(|v| storage_fingerprint(v) == *suppressed_fp);
                let source_absent_or_media =
                    !source_unique.contains_key(k) || source_media.contains(k.as_str());
                if source_absent_or_media && dest_still_suppressed {
                    skipped.insert(k.clone());
                    retained_replace_deleted.insert(k.clone(), suppressed_fp.clone());
                }
            }
        }
    }
    let mut filtered_base: BTreeMap<String, String> = base.clone();
    for key in &skipped {
        source_map.remove(key);
        dest_map.remove(key);
        filtered_base.remove(key);
    }
    let mut merged = merge_into(
        &source_map,
        &dest_map,
        &filtered_base,
        |value| storage_fingerprint(value),
        |_, _| wins,
        |_| false,
        |_| to == PageEngine::Webkit || webkit_can_drop,
        |_| to == PageEngine::Chromium || webkit_can_drop,
    );
    let foreign_drop_keys: HashSet<&str> = foreign_drops.iter().map(|(k, _)| k.as_str()).collect();
    let foreign_replace_keys: HashSet<&str> = foreign_replacements
        .iter()
        .map(|(k, _, _)| k.as_str())
        .collect();
    for key in &skipped {
        if foreign_drop_keys.contains(key.as_str())
            || foreign_replace_keys.contains(key.as_str())
            || retained_replace_deleted.contains_key(key)
            || dest_media.contains(key.as_str())
        {
            continue;
        }
        if let Some(prev_fp) = base.get(key)
            && !dest_ambiguous.contains(key)
        {
            merged.base.insert(key.clone(), prev_fp.clone());
        }
    }
    for (key, value) in &foreign_drops {
        merged.base.remove(key);
        merged.drop.push((key.clone(), value.clone()));
    }
    for (key, _, source_val) in &foreign_replacements {
        merged
            .base
            .insert(key.clone(), storage_fingerprint(source_val));
        merged.put.push((key.clone(), source_val.clone()));
    }
    StorageMergeReport {
        merged,
        foreign_drops,
        foreign_replacements,
        retained_replace_deleted,
        skipped_source,
        source_foreign_for_other,
        unresolved_dest_foreign,
    }
}

pub fn merge_site_storage(
    source: &StorageItems,
    dest: &StorageItems,
    base: &Base,
    wins: bool,
    to: PageEngine,
    webkit_can_drop: bool,
) -> Merged<String> {
    merge_site_storage_detailed(source, dest, base, &Base::new(), wins, to, webkit_can_drop).merged
}

pub fn webkit_write_script(change: &StorageChange) -> String {
    let set = serde_json::to_string(&change.set).unwrap_or_else(|_| "[]".into());
    let remove = serde_json::to_string(&change.remove).unwrap_or_else(|_| "[]".into());
    let remove_if = serde_json::to_string(&change.remove_if).unwrap_or_else(|_| "[]".into());
    let replace_if = serde_json::to_string(&change.replace_if).unwrap_or_else(|_| "[]".into());
    format!(
        r#"const set = JSON.parse({});
const remove = JSON.parse({});
const removeIf = JSON.parse({});
const replaceIf = JSON.parse({});
let satisfied = 0;
let applied = 0;
let foreignRemoved = 0;
const replaceMissing = [];
const replaceLanded = [];
for (const [key, value] of set) {{
  try {{ localStorage.setItem(key, value); satisfied++; applied++; }} catch {{}}
}}
for (const key of remove) {{
  localStorage.removeItem(key);
  satisfied++;
  applied++;
}}
for (const [key, expected] of removeIf) {{
  const current = localStorage.getItem(key);
  if (current === null) {{
    satisfied++;
  }} else if (current === expected) {{
    localStorage.removeItem(key);
    satisfied++;
    applied++;
    foreignRemoved++;
  }}
}}
for (const [key, expected, value] of replaceIf) {{
  const current = localStorage.getItem(key);
  if (current === value) {{
    satisfied++;
    replaceLanded.push(key);
  }} else if (current === expected) {{
    try {{
      localStorage.setItem(key, value);
      satisfied++;
      applied++;
      foreignRemoved++;
      replaceLanded.push(key);
    }} catch {{}}
  }} else if (current === null) {{
    replaceMissing.push(key);
  }}
}}
return JSON.stringify([satisfied, applied, foreignRemoved, replaceMissing, replaceLanded]);"#,
        serde_json::Value::String(set),
        serde_json::Value::String(remove),
        serde_json::Value::String(remove_if),
        serde_json::Value::String(replace_if)
    )
}

pub fn parse_webkit_write_result(text: &str) -> StorageWriteResult {
    if let Ok((satisfied, applied, foreign_removed, replace_missing, replace_landed)) =
        serde_json::from_str::<(u64, u64, u64, Vec<String>, Vec<String>)>(text)
    {
        return StorageWriteResult {
            satisfied,
            applied,
            foreign_removed,
            replace_missing,
            replace_landed,
        };
    }
    if let Ok((satisfied, applied, foreign_removed, replace_missing)) =
        serde_json::from_str::<(u64, u64, u64, Vec<String>)>(text)
    {
        return StorageWriteResult {
            satisfied,
            applied,
            foreign_removed,
            replace_missing,
            replace_landed: Vec::new(),
        };
    }
    if let Ok([satisfied, applied, foreign_removed]) = serde_json::from_str::<[u64; 3]>(text) {
        return StorageWriteResult {
            satisfied,
            applied,
            foreign_removed,
            replace_missing: Vec::new(),
            replace_landed: Vec::new(),
        };
    }
    if let Ok(count) = serde_json::from_str::<u64>(text) {
        return StorageWriteResult {
            satisfied: count,
            applied: count,
            foreign_removed: 0,
            replace_missing: Vec::new(),
            replace_landed: Vec::new(),
        };
    }
    StorageWriteResult::default()
}

#[cfg(test)]
mod tests {
    use super::super::media_storage::{MAX_JSON_BYTES, MAX_JSON_DEPTH, MAX_KEY_BYTES};
    use super::super::{MAX_STORAGE_ORIGINS, cap_bases};
    use super::*;

    #[test]
    fn classifies_drm_caches_and_vetoes_auth_prefs_and_ordinary_data() {
        let widevine_cases = [
            ("encryption", r#"{"value":{"encryption":["widevine"]}}"#),
            ("security_levels", r#"{"value":{"widevine":"L3"}}"#),
            (
                "_watch_cached_capabilities",
                r#"{"value":{"encryption":["widevine"],"security_levels":{"widevine":"L3"},"fairplay":false,"hdr":false}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"initDataTypes":["cenc"],"sessionTypes":["temporary"],"videoCapabilities":[{"contentType":"video/mp4; codecs=\"avc1.640028\"","robustness":"SW_SECURE_CRYPTO"}],"label":""}}"#,
            ),
            ("com.microsoft.playready", r#"{"supported":true}"#),
            ("drm", r#"{"initDataTypes":["cenc"]}"#),
            (
                "drmCapabilities",
                r#"{"drm":{"widevine":{"detected":true}}}"#,
            ),
            ("supportsWidevine", "true"),
            ("activeDrm", "com.widevine.alpha"),
            ("activeDrm", r#""com.microsoft.playready.recommendation""#),
            ("drmCapabilities", r#"{"widevine":"h264"}"#),
            ("widevine", "L1"),
        ];
        for (k, v) in widevine_cases {
            assert!(is_engine_media_storage(k, v), "media: {k}={v}");
            assert!(
                is_foreign_engine_drm_storage(PageEngine::Webkit, k, v),
                "foreign to webkit: {k}={v}"
            );
            assert!(
                !is_foreign_engine_drm_storage(PageEngine::Chromium, k, v),
                "not foreign to chromium: {k}={v}"
            );
        }

        let isolated_not_scrubbed = [
            (
                "drmCapabilities",
                r#"{"com.apple.fps":{"supported":true},"com.widevine.alpha":{"supported":true}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.apple.fps":{"result":{"videoCapabilities":[{"contentType":"video/mp4","supported":true,"hdr":false},{"contentType":"video/webm","supported":false}]}}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"supported":false}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"result":[{"supported":false},{"supported":true}]}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"codecs":["h264","unsupported"]}}"#,
            ),
            ("drm", r#"{"initDataTypes":["cenc"],"supported":false}"#),
            (
                "drmCapabilities",
                r#"{"drm":{"widevine":{"detected":false}}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"drm":{"widevine":{"isDisabled":true}}}"#,
            ),
            ("drmCapabilities", r#"{"widevine":"unsupported,h264"}"#),
            ("drmCapabilities", r#"{"unsupported":["cenc"]}"#),
            ("drm", r#"{"initDataTypes":["cbcs"]}"#),
            ("codecs", r#"["avc1.640028","mp4a.40.2"]"#),
        ];
        for (k, v) in isolated_not_scrubbed {
            assert!(is_engine_media_storage(k, v), "isolated: {k}={v}");
            assert!(
                !is_foreign_engine_drm_storage(PageEngine::Webkit, k, v),
                "must not scrub webkit: {k}={v}"
            );
        }

        assert!(is_foreign_engine_drm_storage(
            PageEngine::Chromium,
            "drmCapabilities",
            r#"{"com.apple.fps":{"supported":true}}"#
        ));

        let ordinary_cases = [
            ("loginState", r#"{"sid":"s1","widevine":true}"#),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"supported":true},"token":"secret"}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"initDataTypes":["cenc"],"label":"Living Room"}}"#,
            ),
            ("drmCapabilities", r#"{"label":""}"#),
            ("playerPrefs", r#"{"quality":"1080p","autoplay":true}"#),
            ("widevine_settings", r#"{"subtitles":"en","volume":0.8}"#),
            ("encryption", "not-a-drm-token"),
            ("notes", "widevine"),
            ("notes", "com.widevine.alpha"),
            ("notes", "L1"),
            ("preferredDrm", "com.widevine.alpha"),
            ("preferredVideoCodec", "h264"),
            ("widevineOptOut", "true"),
            (
                "cache",
                r#"{"drm":"widevine","contentType":"video/mp4; codecs=\"avc1.room1\""}"#,
            ),
            (
                "cache",
                r#"{"drm":"widevine","contentType":"video/mp4; codecs=\"h264"}"#,
            ),
            (
                "drmCapabilities",
                r#"{"com.widevine.alpha":{"sessionToken":"s1"}}"#,
            ),
            (
                "drmCapabilities",
                r#"{"drm":"widevine","version":"sessionSecret123"}"#,
            ),
            ("com.widevine.invalid", r#"{"supported":true}"#),
        ];
        for (k, v) in ordinary_cases {
            assert!(!is_engine_media_storage(k, v), "ordinary: {k}={v}");
            assert!(!is_foreign_engine_drm_storage(PageEngine::Webkit, k, v));
        }
    }

    #[test]
    fn json_and_plain_bounds_and_duplicate_keys_fail_closed() {
        let long_key = "k".repeat(MAX_KEY_BYTES + 1);
        assert!(!is_engine_media_storage(&long_key, "widevine"));

        let padded = format!(
            "{}{}",
            " ".repeat(MAX_JSON_BYTES),
            r#"{"value":{"encryption":["widevine"]}}"#
        );
        assert!(is_engine_media_storage(
            "_watch_cached_capabilities",
            &padded
        ));
        assert!(!is_foreign_engine_drm_storage(
            PageEngine::Webkit,
            "_watch_cached_capabilities",
            &padded
        ));
        assert!(!is_engine_media_storage("ordinaryKey", &padded));

        let dup = r#"{"widevine":true,"widevine":false}"#;
        assert!(!is_engine_media_storage("drmCapabilities", dup));

        let mut deep = r#"{"widevine":true}"#.to_owned();
        for _ in 0..=MAX_JSON_DEPTH {
            deep = format!(r#"{{"value":{deep}}}"#);
        }
        assert!(is_engine_media_storage("drmCapabilities", &deep));
        assert!(!is_foreign_engine_drm_storage(
            PageEngine::Webkit,
            "drmCapabilities",
            &deep
        ));
    }

    #[test]
    fn ordinary_source_replaces_stale_webkit_drm_cache_and_beats_native_cache_when_newer() {
        let wv = r#"{"drm":"widevine"}"#;
        let auth = r#"{"sid":"session-1"}"#;
        let auth_row = vec![("playerState".into(), auth.into())];
        let wv_row = vec![("playerState".into(), wv.into())];
        let report = merge_site_storage_detailed(
            &auth_row,
            &wv_row,
            &Base::new(),
            &Base::new(),
            false,
            PageEngine::Webkit,
            true,
        );
        assert_eq!(
            report.foreign_replacements,
            vec![("playerState".into(), wv.into(), auth.into())]
        );
        assert!(report.foreign_drops.is_empty());

        let suppressed = Base::from([("playerState".into(), storage_fingerprint(auth))]);
        let rebuilt = merge_site_storage_detailed(
            &auth_row,
            &wv_row,
            &Base::new(),
            &suppressed,
            true,
            PageEngine::Webkit,
            true,
        );
        assert!(rebuilt.foreign_replacements.is_empty());
        assert_eq!(
            rebuilt.foreign_drops,
            vec![("playerState".into(), wv.into())]
        );
        assert_eq!(rebuilt.retained_replace_deleted, suppressed);

        let rev_base = Base::from([("playerState".into(), storage_fingerprint(auth))]);
        let reverse = merge_site_storage_detailed(
            &Vec::new(),
            &auth_row,
            &rev_base,
            &suppressed,
            true,
            PageEngine::Chromium,
            true,
        );
        assert!(reverse.merged.drop.is_empty());
        assert_eq!(reverse.retained_replace_deleted, suppressed);

        let untouched_base = Base::from([("playerState".into(), storage_fingerprint(auth))]);
        let skipped_keep = merge_site_storage_detailed(
            &wv_row,
            &auth_row,
            &untouched_base,
            &Base::new(),
            true,
            PageEngine::Webkit,
            true,
        );
        assert_eq!(
            skipped_keep.merged.base.get("playerState"),
            Some(&storage_fingerprint(auth))
        );
        let edited_row = vec![("playerState".into(), r#"{"sid":"session-2"}"#.into())];
        let edited_keep = merge_site_storage_detailed(
            &wv_row,
            &edited_row,
            &untouched_base,
            &Base::new(),
            true,
            PageEngine::Webkit,
            true,
        );
        assert_eq!(
            edited_keep.merged.base.get("playerState"),
            Some(&storage_fingerprint(auth))
        );
        let deleted_keep = merge_site_storage_detailed(
            &wv_row,
            &Vec::new(),
            &untouched_base,
            &Base::new(),
            true,
            PageEngine::Webkit,
            true,
        );
        assert_eq!(
            deleted_keep.merged.base.get("playerState"),
            Some(&storage_fingerprint(auth))
        );
    }

    #[test]
    fn duplicate_entries_script_parsing_and_ledger_caps_behave_safely() {
        let dup_src = vec![
            ("encryption".into(), r#"{"drm":"widevine"}"#.into()),
            ("encryption".into(), r#"{"sid":"session-1"}"#.into()),
        ];
        let dup_dst = vec![("encryption".into(), r#"{"drm":"widevine"}"#.into())];
        let report = merge_site_storage_detailed(
            &dup_src,
            &dup_dst,
            &Base::new(),
            &Base::new(),
            true,
            PageEngine::Webkit,
            true,
        );
        assert!(report.foreign_drops.is_empty());
        assert!(report.unresolved_dest_foreign);

        let script = webkit_write_script(&StorageChange {
            remove_if: vec![("encryption".into(), "wv".into())],
            replace_if: vec![("playerState".into(), "wv".into(), "ok".into())],
            ..StorageChange::default()
        });
        assert!(script.contains("replaceMissing") && script.contains("replaceLanded"));
        assert_eq!(
            parse_webkit_write_result(r#"[2,2,2,["gone"],["playerState"]]"#),
            StorageWriteResult {
                satisfied: 2,
                applied: 2,
                foreign_removed: 2,
                replace_missing: vec!["gone".into()],
                replace_landed: vec!["playerState".into()],
            }
        );
        assert_eq!(
            parse_webkit_write_result(r#"[2,1,1,["gone"]]"#),
            StorageWriteResult {
                satisfied: 2,
                applied: 1,
                foreign_removed: 1,
                replace_missing: vec!["gone".into()],
                replace_landed: Vec::new(),
            }
        );

        let mut ledger = ProfileLedger::default();
        ledger.replace_deleted.insert(
            "https://keep.test".into(),
            Base::from([("playerState".into(), "fp".into())]),
        );
        for i in 0..=MAX_STORAGE_ORIGINS {
            let origin = format!("https://o{i}.test");
            ledger
                .storage
                .insert(origin, Base::from([("k".into(), "v".into())]));
        }
        cap_bases(&mut ledger);
        assert!(ledger.storage.len() <= MAX_STORAGE_ORIGINS);
        assert!(ledger.replace_deleted.contains_key("https://keep.test"));
    }
}
