use serde_json::Value;

use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn extensions_changed(&self) {
        self.refresh_toolbar_extensions();
        self.refresh_extension_settings();
    }

    pub(crate) fn extension_action_needs_list(&self, service: &ardia_engine::ServiceEvent) -> bool {
        if service.payload.get("kind").and_then(Value::as_str) == Some("registry") {
            return true;
        }
        let Some(id) = service.payload.get("id").and_then(Value::as_str) else {
            return false;
        };
        if !crate::import_readers::extensions::is_extension_id(id) {
            return false;
        }
        let source = service
            .profile
            .as_deref()
            .map(ardia_state::downloads::engine_profile_of_folder);
        let state = self.store.snapshot();
        self.bridge
            .lock()
            .extension_lists
            .iter()
            .any(|(profile, items)| {
                source.is_none_or(|source| source == state.engine_profile(profile))
                    && !items.iter().any(|(item, _)| item.id == id)
            })
    }

    pub(crate) fn refresh_toolbar_extensions(&self) {
        let profiles = {
            let mut bridge = self.bridge.lock();
            bridge.clear_action_states();
            bridge
                .action_refresh
                .mark_refreshed(std::time::Instant::now());
            let profiles: std::collections::HashSet<_> = bridge
                .extension_loads
                .keys()
                .chain(bridge.extension_lists.keys())
                .cloned()
                .collect();
            if !bridge.extension_lists.is_empty() {
                bridge.extension_lists.clear();
                bridge.extension_lists_revision = bridge.extension_lists_revision.wrapping_add(1);
            }
            profiles
        };
        for profile in profiles {
            self.reload_extensions(&profile);
        }
        self.refresh_snapshots();
    }
}
