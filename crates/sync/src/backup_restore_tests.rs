use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::json;
use state::actions::Action;
use state::settings::SettingsPatch;
use state::sync_api::SyncState;
use state::sync_engine::sync_core::{SyncKeys, phrase};
use tempfile::TempDir;

use crate::rebase_tests::store_of;
use crate::store::codec::LOCK;
use crate::tests::{Mac, mac, open_engine, tmp};
use crate::{APP_SCOPE, QUIT_WAIT, SyncEngine};

fn shut_down(engine: &SyncEngine) {
    let settled = engine.shutdown_by(Instant::now() + QUIT_WAIT);
    assert!(settled.finished && settled.succeeded);
}

fn reopened(engine: &SyncEngine) {
    let status = engine.status();
    assert_ne!(
        status.state,
        SyncState::Stalled,
        "reopened engine stalled: {:?}",
        status.error
    );
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == LOCK {
            continue;
        }
        let target = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn restore_dir(backup: &Path, target: &Path) {
    for entry in fs::read_dir(target).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }
    copy_dir(backup, target);
}

fn set_setting(m: &Mac, key: &str, value: &str) {
    let patch = SettingsPatch::new().set(key, value);
    m.store
        .dispatch(Action::UpdateSettings {
            patch,
            from_sync: false,
        })
        .unwrap();
}

fn setting(m: &Mac, key: &str) -> Option<serde_json::Value> {
    m.store.snapshot().settings.get(key)
}

fn paired_with_backup(prefix: &str) -> (TempDir, Mac, Mac) {
    let (folder, mut a, b) = (
        tmp(),
        mac(&format!("{prefix}-a")),
        mac(&format!("{prefix}-b")),
    );
    let path = a.turn_on_dir(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    b.cycles(2);
    a.cycles(2);

    set_setting(&a, "searchEngine", "duckduckgo");
    a.cycles(1);
    b.cycles(1);
    assert_eq!(setting(&b, "searchEngine"), Some(json!("duckduckgo")));

    shut_down(&a.engine);
    let backup_dir = tmp();
    copy_dir(a.data.path(), backup_dir.path());
    let backup_session = (*a.store.snapshot()).clone();

    a.store = store_of(backup_session.clone(), &format!("{prefix}-after-backup"));
    a.engine = open_engine(a.data.path(), a.store.clone(), &a.name);
    reopened(&a.engine);

    set_setting(&a, "appearance", "dark");
    a.cycles(1);
    set_setting(&a, "bookmarksBar", "always");
    a.cycles(1);
    b.cycles(1);
    assert_eq!(setting(&b, "appearance"), Some(json!("dark")));
    assert_eq!(setting(&b, "bookmarksBar"), Some(json!("always")));

    shut_down(&a.engine);
    restore_dir(backup_dir.path(), a.data.path());
    a.store = store_of(backup_session, &format!("{prefix}-restored"));
    a.engine = open_engine(a.data.path(), a.store.clone(), &a.name);
    reopened(&a.engine);

    (folder, a, b)
}

fn app_scope_dir(m: &Mac, folder: &Path) -> PathBuf {
    let entropy = phrase::entropy(&m.words()).unwrap();
    let keys = SyncKeys::new(&entropy[..]);
    folder
        .join(keys.chain_tag())
        .join(keys.scope_tag(APP_SCOPE))
}

#[test]
fn restored_backup_reopened_through_load_saved_state_delivers_app_scope_edits() {
    let (_folder, a, b) = paired_with_backup("app-restore");
    assert!(a.engine.inner.lock().scopes[APP_SCOPE].rebase.is_none());

    a.cycles(1);
    assert_eq!(setting(&a, "appearance"), Some(json!("dark")));
    assert_eq!(setting(&a, "bookmarksBar"), Some(json!("always")));

    set_setting(&a, "interfaceStyle", "classic");
    a.cycles(1);
    set_setting(&a, "addressBar", "sidebar");
    a.cycles(1);
    b.cycles(1);

    assert_eq!(setting(&b, "interfaceStyle"), Some(json!("classic")));
    assert_eq!(setting(&b, "addressBar"), Some(json!("sidebar")));
}

#[test]
fn startup_app_scope_edit_after_backup_restore_keeps_pre_restore_edits_and_reaches_peers() {
    let (_folder, a, b) = paired_with_backup("app-startup-edit");

    set_setting(&a, "interfaceStyle", "classic");
    a.cycles(1);
    b.cycles(1);

    assert_eq!(setting(&a, "appearance"), Some(json!("dark")));
    assert_eq!(setting(&a, "bookmarksBar"), Some(json!("always")));
    assert_eq!(setting(&a, "interfaceStyle"), Some(json!("classic")));
    assert_eq!(setting(&b, "interfaceStyle"), Some(json!("classic")));
}

#[test]
fn damaged_app_file_does_not_stall_local_edits_after_restart() {
    let (folder, mut a, b) = (tmp(), mac("damaged-a"), mac("damaged-b"));
    let path = a.turn_on_dir(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    b.cycles(2);
    a.cycles(2);

    let corrupt = app_scope_dir(&a, folder.path()).join("aaaaaaaaaaaaaaaaaaaaaaaaaa.nns");
    fs::write(&corrupt, b"not a valid sealed file").unwrap();

    shut_down(&a.engine);
    let session = (*a.store.snapshot()).clone();
    a.store = store_of(session, "damaged-relaunch");
    a.engine = open_engine(a.data.path(), a.store.clone(), &a.name);
    reopened(&a.engine);

    set_setting(&a, "appearance", "dark");
    a.cycles(1);
    b.cycles(1);

    assert!(
        a.engine.inner.lock().scopes[APP_SCOPE]
            .damaged
            .contains_key("aaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(setting(&b, "appearance"), Some(json!("dark")));
}
