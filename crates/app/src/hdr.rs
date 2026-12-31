use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use engine::launch::LaunchOptions;
use serde_json::Value;

use crate::cli::LaunchConfig;
use crate::coordinator::AppCoordinator;

pub const MARKER: &str = "disable-hdr";
const KEY: &str = "hdrContent";
static WARNED_UNKEPT: AtomicBool = AtomicBool::new(false);

pub fn disabled(data_dir: &Path, config_dir: &Path) -> bool {
    crate::plugins::folders::config_file_settings(config_dir)
        .get(KEY)
        .and_then(Value::as_bool)
        .map(|enabled| !enabled)
        .unwrap_or_else(|| data_dir.join(MARKER).is_file())
}

pub fn apply_to(config: &LaunchConfig, options: &mut LaunchOptions) {
    let config_dir = crate::plugins::folders::config_dir_for(&config.data_dir, config.scratch);
    options.disable_hdr = disabled(&config.data_dir, &config_dir);
}

pub fn launch_options(config: &LaunchConfig) -> LaunchOptions {
    let mut options = config.launch_options();
    apply_to(config, &mut options);
    options
}

pub fn remember_disabled(data_dir: &Path, disable: bool) -> std::io::Result<bool> {
    let marker = data_dir.join(MARKER);
    let already_disabled = match marker.metadata() {
        Ok(metadata) => metadata.is_file(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if already_disabled == disable {
        return Ok(false);
    }
    if disable {
        std::fs::write(&marker, b"")?;
    } else {
        std::fs::remove_file(&marker)?;
    }
    Ok(true)
}

impl AppCoordinator {
    pub(crate) fn apply_hdr_content(&self, enabled: bool) {
        let Some(dir) = self.config.data_dir.as_deref() else {
            return;
        };
        if self.bridge.lock().hdr_content_kept == Some(enabled) {
            return;
        }
        let state = if enabled { "on" } else { "off" };
        match remember_disabled(dir, !enabled) {
            Ok(changed) => {
                self.bridge.lock().hdr_content_kept = Some(enabled);
                if changed {
                    log::info!("HDR content is {state} from the next launch");
                }
            }
            Err(problem) if !WARNED_UNKEPT.swap(true, Ordering::Relaxed) => {
                log::warn!("HDR content couldn't be kept {state} for the next launch: {problem}")
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_beside_the_data_and_read_back_at_launch() {
        let dir = tempfile::tempdir().expect("a folder");
        let config = dir.path().join("config");
        assert!(!disabled(dir.path(), &config));
        assert!(remember_disabled(dir.path(), true).expect("kept"));
        assert!(dir.path().join(MARKER).is_file());
        #[cfg(unix)]
        assert!(remember_disabled(&dir.path().join(MARKER), false).is_err());
        assert!(disabled(dir.path(), &config));
        assert!(!remember_disabled(dir.path(), true).expect("already kept"));
        assert!(remember_disabled(dir.path(), false).expect("dropped"));
        assert!(!dir.path().join(MARKER).exists());
        assert!(!disabled(dir.path(), &config));
        assert!(!remember_disabled(dir.path(), false).expect("already on"));
    }

    #[test]
    fn a_config_file_edited_while_ardia_was_closed_reaches_the_very_next_launch() {
        let dir = tempfile::tempdir().expect("a folder");
        let config = dir.path().join("config");
        std::fs::create_dir(&config).expect("a config folder");
        let write = |text: &str| std::fs::write(config.join("config.json"), text).expect("written");
        write(r#"{"settings":{"hdrContent":false}}"#);
        assert!(disabled(dir.path(), &config));
        remember_disabled(dir.path(), true).expect("kept");
        write(r#"{"settings":{"hdrContent":true}}"#);
        assert!(!disabled(dir.path(), &config));
        write(r#"{"settings":{"adaptiveDarkMode":true}}"#);
        assert!(disabled(dir.path(), &config));
        write("not json");
        assert!(disabled(dir.path(), &config));
    }

    #[test]
    fn hdr_disabled_in_settings_reaches_the_next_engine_launch() {
        let dir = tempfile::tempdir().expect("scratch");
        let data = dir.path().to_str().expect("utf8").to_owned();
        let launch = || {
            let env = |name: &str| (name == "ARDIA_DATA_DIR").then(|| data.clone());
            match crate::cli::parse(["ardia"].map(std::ffi::OsString::from), &env) {
                crate::cli::CliOutcome::Run(config) => launch_options(&config).to_args(),
                crate::cli::CliOutcome::Exit { message, .. } => panic!("no launch: {message}"),
            }
        };
        let expected = format!(
            "--force-color-profile={}",
            engine::launch::DISABLE_HDR_COLOR_PROFILE
        );
        assert!(!launch().contains(&expected));
        remember_disabled(dir.path(), true).expect("kept");
        assert!(launch().contains(&expected));
        remember_disabled(dir.path(), false).expect("dropped");
        assert!(!launch().contains(&expected));
        let config = dir.path().join("config");
        std::fs::create_dir(&config).expect("a config folder");
        std::fs::write(
            config.join("config.json"),
            r#"{"settings":{"hdrContent":false}}"#,
        )
        .expect("written");
        assert!(launch().contains(&expected));
    }

    #[test]
    fn turning_hdr_off_here_or_by_sync_keeps_it_for_the_next_launch() {
        let dir = tempfile::tempdir().expect("a folder");
        let store = std::sync::Arc::new(crate::test_fixtures::fresh_store(
            state::ids::IdGen::with_launch("hdr-content"),
        ));
        let engine: std::sync::Arc<dyn engine::BrowserEngine> =
            std::sync::Arc::new(engine::MockBrowserEngine::started());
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
        let config = dir.path().join("config");
        let disabled_for_next_launch = || disabled(dir.path(), &config);
        assert!(!disabled_for_next_launch());
        let set = |key: &str, on: bool, from_sync: bool| {
            app.dispatch_action(state::Action::UpdateSettings {
                patch: state::settings::SettingsPatch::new().set(key, on),
                from_sync,
            })
            .expect("the setting changes");
            app.pump();
        };
        set(KEY, false, false);
        assert!(disabled_for_next_launch());
        set(KEY, true, true);
        assert!(!disabled_for_next_launch());
        assert!(!dir.path().join(MARKER).exists());
        set(KEY, false, true);
        assert!(disabled_for_next_launch());
        set(KEY, true, false);
        std::fs::create_dir(dir.path().join(MARKER)).expect("a folder in the marker's place");
        set(KEY, false, false);
        assert!(!disabled_for_next_launch());
        std::fs::remove_dir(dir.path().join(MARKER)).expect("the blocker goes");
        set("adaptiveDarkMode", true, false);
        assert!(disabled_for_next_launch());
    }

    #[test]
    fn the_setting_is_on_by_default_synced_and_a_config_file_key() {
        let settings = state::settings::Settings::default();
        assert!(settings.hdr_content);
        let info = state::settings::SETTINGS
            .iter()
            .find(|info| info.key == KEY)
            .expect("listed");
        assert!(info.synced, "hdrContent syncs");
        assert!(info.config_file, "config.json can set it");
        assert!(crate::plugins::defaults::CONFIG_SETTING_KEYS.contains(&KEY));
    }

    #[test]
    fn the_daily_settings_snapshot_carries_the_setting() {
        let off = state::settings::Settings {
            hdr_content: false,
            ..state::settings::Settings::default()
        };
        let props = crate::telemetry_snapshot::settings_props(&off);
        assert_eq!(props["setting_hdrContent"], "false");
        assert_eq!(props["default_hdrContent"], "true");
    }
}
