use std::sync::Arc;

use crate::plugins::marketplace::OfficialCatalog;

use super::Manager;

impl Manager {
    pub(super) fn apply_refreshed_official_catalog(self: &Arc<Self>, official: OfficialCatalog) {
        if self.closing() {
            return;
        }
        self.programs.set_official(official);
        self.rediscover();
        self.env.changed();
    }

    pub fn refresh_official_catalog_in_background(self: &Arc<Self>) {
        if self.config.isolated || crate::plugins::marketplace::official_key_ring().is_empty() {
            return;
        }
        let weak = Arc::downgrade(self);
        let data_dir = self.config.data_dir.clone();
        let spawned = crate::counted::thread_under(
            "ardia-plugins-official-catalog",
            crate::counted::token(),
            move || match crate::plugins::marketplace::fetch_official_catalog(&data_dir) {
                Ok(official) => {
                    if let Some(manager) = weak.upgrade() {
                        manager.apply_refreshed_official_catalog(official);
                    }
                }
                Err(problem) => {
                    log::warn!(target: "ardia_app::plugins::v3", "official catalog refresh failed, keeping the verified pin: {problem}");
                }
            },
        );
        if spawned.is_err() {
            log::warn!(target: "ardia_app::plugins::v3", "couldn't start the official catalog refresh");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ardia_state::{Action, BrowserState, TabId};
    use serde_json::{Value, json};

    use super::*;
    use crate::plugins::folders::{PinEntry, bundled_coming_soon, bundled_pin};
    use crate::plugins::v3::env::{DevtoolsOp, Done, Guard, V3Env, Watcher};
    use crate::plugins::v3::manager::ManagerConfig;
    use crate::plugins::v3::ui::{UiOp, UiSink};

    struct StubEnv {
        changed: AtomicUsize,
    }

    impl V3Env for StubEnv {
        fn state(&self) -> Option<Arc<BrowserState>> {
            None
        }
        fn watch(&self, _changed: Watcher) -> Option<Guard> {
            None
        }
        fn dispatch(&self, _action: Action) -> Result<Option<TabId>, String> {
            Ok(None)
        }
        fn control(&self, _method: &str, _params: Value, done: Done) {
            done(Ok(Value::Null));
        }
        fn devtools(&self, _op: DevtoolsOp, done: Done) {
            done(Ok(Value::Null));
        }
        fn changed(&self) {
            self.changed.fetch_add(1, Ordering::AcqRel);
        }
        fn toast(&self, _title: &str, _message: &str) {}
    }

    struct StubSink;

    impl UiSink for StubSink {
        fn send(&self, _op: UiOp) {}
    }

    #[test]
    fn official_catalog_refresh_recovers_network_only_official_plugins() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let config_dir = dir.path().join("config");
        let plugin_dir = data_dir
            .join(crate::plugins::v3::discovery::DATA_FOLDER)
            .join("net-official");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join("index.js"), "export default {};\n").unwrap();
        std::fs::write(
            plugin_dir.join("plugin.json"),
            json!({
                "manifest": 3,
                "id": "net-official",
                "name": "Network Official",
                "version": "1.0.0",
                "description": "Official plugin listed only in the network catalog.",
                "official": true,
                "main": "index.js"
            })
            .to_string(),
        )
        .unwrap();

        let env = Arc::new(StubEnv {
            changed: AtomicUsize::new(0),
        });
        let manager = Manager::new(
            ManagerConfig {
                data_dir,
                config_dir,
                isolated: true,
                persist_grants: false,
            },
            Arc::clone(&env) as Arc<dyn V3Env>,
            Arc::new(StubSink),
        );
        manager.discover();

        let before = manager
            .plugins
            .lock()
            .get("net-official")
            .unwrap()
            .found
            .manifest
            .is_err();
        assert!(
            before,
            "network-only official plugin must fail discovery before the refreshed catalog arrives"
        );

        let mut pins = bundled_pin();
        pins.push(PinEntry {
            name: "net-official".into(),
            title: "Network Official".into(),
            icon: "puzzlepiece.extension".into(),
            version: "1.0.0".into(),
            sha256: "a".repeat(64),
            trusted: Vec::new(),
            preselected: false,
            blurb: "Official plugin listed only in the network catalog.".into(),
            file: Some("net-official-1.0.0.tar.gz".into()),
            url: Some("https://ardia.dev/net-official-1.0.0.tar.gz".into()),
            reserved_programs: Vec::new(),
            example: None,
            legacy_install: None,
            v3: true,
        });
        let changed_before = env.changed.load(Ordering::Acquire);
        manager.apply_refreshed_official_catalog(OfficialCatalog {
            pins,
            coming_soon: bundled_coming_soon().to_vec(),
        });

        let recovered = manager
            .plugins
            .lock()
            .get("net-official")
            .unwrap()
            .found
            .manifest
            .as_ref()
            .ok()
            .map(|manifest| manifest.id.clone());
        assert_eq!(recovered.as_deref(), Some("net-official"));
        assert!(env.changed.load(Ordering::Acquire) > changed_before);
    }
}
