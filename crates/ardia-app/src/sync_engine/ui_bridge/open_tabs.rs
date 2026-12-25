use ardia_state::ProfileId;
use ardia_ui::sync_api::SyncState;

use super::{running, status};
use crate::coordinator::AppCoordinator;

pub(crate) fn open_tabs_sync(coordinator: &AppCoordinator) -> impl Fn(&ProfileId) -> bool {
    let status = status(coordinator);
    let runs = running(coordinator).is_some();
    let chosen = status.data_types.get("tabs").copied();
    let state = status.engine.state;
    let pausing = !runs && matches!(state, SyncState::Paused | SyncState::Starting);
    let assumed = pausing && status.enabled && status.folder.is_none() && chosen != Some(false);
    let unread =
        !runs && (!status.loaded || assumed || !status.enabled && !status.errors.is_empty());
    let failed = !status.enabled && !pausing && state != SyncState::Off;
    let tabs = status.enabled && chosen.unwrap_or(status.joining);
    move |profile| {
        let mut links = status.profiles.iter();
        let link = links.find(|link| link.profile_id == *profile);
        unread || failed || tabs && link.map_or(status.joining, |link| link.enabled)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use ardia_ui::UiHost;
    use ardia_ui::host::SyncCommand;
    use ardia_ui::sync_api::SyncAction;
    use serde_json::json;

    use super::super::shared_folders;
    use super::super::stop_tests::{pump_until, started};
    use super::*;

    const PROFILE: &str = "default";

    fn paused_with(data: &Path, enabled: bool, tabs: bool) -> Arc<AppCoordinator> {
        let doc = json!({"v": 1, "enabled": enabled, "folder": data.join("not-mounted"),
            "deviceId": "dev", "types": {"tabs": tabs},
            "profiles": {PROFILE: {"syncId": "s1", "enabled": true}}});
        std::fs::write(data.join("sync.json"), doc.to_string()).unwrap();
        std::fs::write(data.join("sync-key-dev"), [7u8; 32]).unwrap();
        std::fs::write(data.join("launch-sync.json"), r#"{"unfinishedLoads":2}"#).unwrap();
        let app = started(data, "open-tabs-paused");
        pump_until(&app, "the paused start", || shared_folders(&app).is_some());
        assert_eq!(status(&app).engine.state, SyncState::Paused);
        app
    }

    fn syncs(app: &AppCoordinator) -> bool {
        open_tabs_sync(app)(&ProfileId::new(PROFILE))
    }

    #[test]
    fn open_tabs_count_as_synced_from_an_unread_pause_until_sync_runs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let app = paused_with(data.path(), true, true);
        assert!(syncs(&app), "nobody opened the settings");
        let _reply = app.sync_action(SyncAction::SyncNow);
        assert!(running(&app).is_none());
        assert_eq!(status(&app).engine.state, SyncState::Starting);
        assert!(syncs(&app), "right after Sync Now");
        pump_until(&app, "sync running", || {
            assert!(syncs(&app), "while sync loads and once it runs");
            running(&app).is_some()
        });
        app.begin_shutdown();
    }

    #[test]
    fn in_an_unread_pause_only_a_choice_about_open_tabs_changes_the_answer() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let app = paused_with(data.path(), true, true);
        let choices = [
            ("bookmarks", false, true),
            ("tabs", false, false),
            ("bookmarks", true, false),
            ("tabs", true, true),
        ];
        for (data_type, on, expected) in choices {
            app.sync_command(SyncCommand::SetType {
                data_type: data_type.to_owned(),
                on,
            });
            assert_eq!(syncs(&app), expected, "{data_type}: {on}");
        }
        app.begin_shutdown();
    }

    #[test]
    fn a_pause_goes_by_the_saved_choice_once_the_settings_were_opened() {
        for (enabled, tabs) in [(true, true), (true, false), (false, true)] {
            let _scope = crate::control_scope::ControlScope::isolated();
            let data = tempfile::tempdir().unwrap();
            let app = paused_with(data.path(), enabled, tabs);
            assert!(syncs(&app), "nothing was read yet");
            app.sync_command(SyncCommand::Refresh);
            pump_until(&app, "the saved choice", || status(&app).folder.is_some());
            assert_eq!(status(&app).engine.state, SyncState::Paused);
            assert_eq!(syncs(&app), enabled && tabs, "on: {enabled}, tabs: {tabs}");
            app.begin_shutdown();
        }
    }
}
