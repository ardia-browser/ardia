use std::path::Path;

use crate::coordinator::AppCoordinator;

pub const OFFERED: bool = cfg!(target_os = "macos");
pub const MARKER: &str = "middle-click-autoscroll";

pub fn chosen(data_dir: &Path) -> bool {
    OFFERED && data_dir.join(MARKER).is_file()
}

pub fn remember(data_dir: &Path, on: bool) -> std::io::Result<bool> {
    let marker = data_dir.join(MARKER);
    if marker.is_file() == on {
        return Ok(false);
    }
    if on {
        std::fs::write(&marker, b"")?;
    } else {
        std::fs::remove_file(&marker)?;
    }
    Ok(true)
}

impl AppCoordinator {
    pub(crate) fn apply_middle_click_autoscroll(&self, on: bool) {
        if !OFFERED {
            return;
        }
        let Some(dir) = self.config.data_dir.as_deref() else {
            return;
        };
        if self.bridge.lock().middle_click_autoscroll_kept.replace(on) == Some(on) {
            return;
        }
        let state = if on { "on" } else { "off" };
        match remember(dir, on) {
            Ok(true) => log::info!("middle-click autoscroll is {state} from the next launch"),
            Ok(false) => {}
            Err(problem) => {
                log::warn!(
                    "middle-click autoscroll couldn't be kept {state} for the next launch: {problem}"
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_beside_the_data_and_read_back_at_launch() {
        let dir = tempfile::tempdir().expect("a folder");
        assert!(!chosen(dir.path()));
        assert!(remember(dir.path(), true).expect("kept"));
        assert!(dir.path().join(MARKER).is_file());
        assert_eq!(chosen(dir.path()), OFFERED);
        assert!(!remember(dir.path(), true).expect("kept"));
        assert!(remember(dir.path(), false).expect("dropped"));
        assert!(!dir.path().join(MARKER).exists());
        assert!(!chosen(dir.path()));
        assert!(!remember(dir.path(), false).expect("already off"));
    }

    #[test]
    fn turning_the_setting_on_here_or_by_sync_keeps_it_for_the_next_launch() {
        let dir = tempfile::tempdir().expect("a folder");
        let store = std::sync::Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(Default::default()),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("middle-click-autoscroll"),
        ));
        let engine: std::sync::Arc<dyn ardia_engine::BrowserEngine> =
            std::sync::Arc::new(ardia_engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine,
            crate::CoordinatorConfig {
                data_dir: Some(dir.path().to_path_buf()),
                ..crate::CoordinatorConfig::default()
            },
        );
        app.start();
        app.pump();
        let kept_for_next_launch = || chosen(dir.path());
        assert!(!kept_for_next_launch());
        let set = |on: bool, from_sync: bool| {
            app.dispatch_action(ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("middleClickAutoscroll", on),
                from_sync,
            })
            .expect("the setting changes");
            app.pump();
        };
        set(true, false);
        assert_eq!(kept_for_next_launch(), OFFERED);
        set(false, true);
        assert!(!kept_for_next_launch());
        assert!(!dir.path().join(MARKER).exists());
        set(true, true);
        assert_eq!(kept_for_next_launch(), OFFERED);
    }

    #[test]
    fn the_setting_is_off_by_default_synced_and_a_config_file_key() {
        let settings = ardia_state::settings::Settings::default();
        assert!(!settings.middle_click_autoscroll);
        let info = ardia_state::settings::SETTINGS
            .iter()
            .find(|info| info.key == "middleClickAutoscroll")
            .expect("listed");
        assert!(info.synced, "middleClickAutoscroll syncs");
        assert!(info.config_file, "config.json can set it");
        assert!(crate::plugins::defaults::CONFIG_SETTING_KEYS.contains(&"middleClickAutoscroll"));
    }

    #[test]
    fn the_daily_settings_snapshot_carries_the_setting() {
        let on = ardia_state::settings::Settings {
            middle_click_autoscroll: true,
            ..ardia_state::settings::Settings::default()
        };
        let props = crate::telemetry_snapshot::settings_props(&on);
        assert_eq!(props["setting_middleClickAutoscroll"], "true");
        assert_eq!(props["default_middleClickAutoscroll"], "false");
    }
}
