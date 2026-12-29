use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use ardia_engine::Services;
use ardia_state::downloads::engine_profile_of_folder;
use ardia_state::{BrowserState, ProfileId};
use ardia_webkit::web_extensions::{self, WebExtension};
use serde_json::Value;

use crate::coordinator::AppCoordinator;
use crate::new_tab_pages::store_folder;
use crate::settings_services::enabled_extension_ids;

fn names(grant: &Value, key: &str) -> BTreeSet<String> {
    grant
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn wanted(listed: &Value, grants: &Value, profile_dir: &Path) -> Vec<WebExtension> {
    let rows: HashMap<&str, &Value> = listed
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row.get("id")?.as_str()?, row)))
        .collect();
    grants
        .get("grants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|grant| {
            let id = grant.get("id")?.as_str()?;
            let row = rows.get(id)?;
            let version = row.get("version").and_then(Value::as_str);
            let unpacked = row
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from);
            Some(WebExtension {
                id: id.to_owned(),
                version: version.unwrap_or_default().to_owned(),
                folder: unpacked.or_else(|| store_folder(profile_dir, id, version))?,
                apis: names(grant, "apis"),
                hosts: names(grant, "hosts"),
            })
        })
        .collect()
}

impl AppCoordinator {
    pub(crate) fn follow_webkit_extensions_setting(&self, state: &BrowserState) {
        if web_extensions::set_enabled(state.settings.webkit_extensions) {
            for profile in state.profiles.keys() {
                self.sync_webkit_extensions(profile);
            }
        }
    }

    pub(crate) fn webkit_extension_grants_changed(&self, folder: Option<&str>) {
        let state = self.store().snapshot();
        let source = folder.map(engine_profile_of_folder);
        for profile in state.profiles.keys().filter(|profile| {
            source.is_none_or(|source| {
                source == engine_profile_of_folder(&state.engine_profile(profile))
            })
        }) {
            self.sync_webkit_extensions(profile);
        }
    }

    pub(crate) fn sync_webkit_extensions(&self, profile: &ProfileId) {
        let state = self.store().snapshot();
        if !state.settings.webkit_extensions || !self.offers_webkit() || profile.is_incognito() {
            return;
        }
        let (Some(engine), Some(dir)) = (self.engine(), self.service_profile_dir(profile)) else {
            return;
        };
        let read = {
            let mut bridge = self.bridge.lock();
            let read = bridge.webkit.extension_reads.entry(profile.clone());
            let read = read.or_default();
            *read = read.wrapping_add(1);
            *read
        };
        let me = self.weak();
        let profile = profile.clone();
        let engine_profile = state.engine_profile(&profile);
        let executor = self.background_executor.get().cloned();
        self.spawn(async move {
            let services = Services::new(engine.as_ref(), &dir);
            let Ok(listed) = services.extensions().list_summary().await else {
                return;
            };
            let ids = enabled_extension_ids(&listed);
            let Ok(grants) = services.extensions().active_grants(&ids).await else {
                return;
            };
            let found = crate::counted::prepare_in_background(
                executor.as_ref(),
                "ardia-webkit-extensions",
                move || wanted(&listed, &grants, Path::new(&dir)),
            )
            .await;
            let (Ok(found), Some(me)) = (found, me.upgrade()) else {
                return;
            };
            me.post(move |me| {
                let latest = me
                    .bridge
                    .lock()
                    .webkit
                    .extension_reads
                    .get(&profile)
                    .copied();
                if latest == Some(read) {
                    web_extensions::settle(&engine_profile, found);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const STORE: &str = "nffaoalbilbmmfgbnbgppjihopabppdk";
    const UNPACKED: &str = "aaaabbbbccccddddeeeeffffgggghhhh";

    #[test]
    fn only_granted_extensions_with_files_run_and_only_where_chromium_lets_them() {
        let profile = tempfile::tempdir().unwrap();
        let folder = profile.path().join("Extensions").join(STORE).join("1.2_0");
        std::fs::create_dir_all(&folder).unwrap();
        let listed = json!({ "extensions": [
            { "id": STORE, "version": "1.2", "enabled": true },
            { "id": UNPACKED, "version": "3", "enabled": true, "path": "/work/subtitles" },
            { "id": "gone", "version": "1", "enabled": true },
            { "id": "off", "version": "1", "enabled": false, "path": "/work/off" },
        ] });
        let grants = json!({ "grants": [
            { "id": STORE, "apis": ["storage"], "hosts": ["https://a.example/*"], "withheld": ["*://*/*"] },
            { "id": UNPACKED, "apis": [], "hosts": [] },
            { "id": "gone", "apis": [], "hosts": [] },
        ] });
        let found = wanted(&listed, &grants, profile.path());
        assert_eq!(
            found,
            vec![
                WebExtension {
                    id: STORE.into(),
                    version: "1.2".into(),
                    folder,
                    apis: BTreeSet::from(["storage".to_owned()]),
                    hosts: BTreeSet::from(["https://a.example/*".to_owned()]),
                },
                WebExtension {
                    id: UNPACKED.into(),
                    version: "3".into(),
                    folder: "/work/subtitles".into(),
                    ..WebExtension::default()
                },
            ]
        );
    }
}
