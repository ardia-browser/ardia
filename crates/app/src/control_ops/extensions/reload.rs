use std::sync::Weak;

use engine::Services;
use serde_json::{Value, json};
use state::extension_rules::ExtensionInstallSource;

use super::super::kit::{EngineTarget, didnt, failed, no_window, now};
use super::{extension_of, flag, fresh, name_of, sites, still_serving};
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;

fn extension_enabled(row: &Value) -> bool {
    let state = row
        .get("state")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    match row.get("enabled").and_then(Value::as_bool) {
        Some(false) => false,
        Some(true) => state.is_none_or(|s| s == "ENABLED"),
        None => state == Some("ENABLED"),
    }
}

fn extension_state(row: &Value, enabled: bool) -> String {
    row.get("state")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && (enabled || *s != "ENABLED"))
        .unwrap_or(if enabled { "ENABLED" } else { "DISABLED" })
        .to_owned()
}

fn is_unpacked(before: &Value, after: &Value) -> bool {
    ExtensionInstallSource::from_engine_row(before) == ExtensionInstallSource::Unpacked
        || ExtensionInstallSource::from_engine_row(after) == ExtensionInstallSource::Unpacked
}

pub(super) fn verify_post_reload(
    before: &Value,
    after: Option<&Value>,
) -> Result<Value, ControlError> {
    let before_name = name_of(before);
    let was_enabled = extension_enabled(before);
    let Some(after) = after else {
        return Err(didnt(format!(
            "{before_name} wasn't in the profile's extensions when Ardia read them back after reloading."
        )));
    };
    let after_name = name_of(after);
    let name = if after_name.is_empty() {
        before_name
    } else {
        after_name
    };
    let now_enabled = extension_enabled(after);
    let state = extension_state(after, now_enabled);
    if was_enabled && !now_enabled {
        let reason = if flag(after, "blockedByPolicy") {
            format!("{name} reloaded, but Chromium left it disabled by policy.")
        } else if is_unpacked(before, after) {
            format!(
                "{name} reloaded, but Chromium left the unpacked extension disabled (Developer Mode may be off)."
            )
        } else if state != "DISABLED" {
            format!("{name} reloaded, but Chromium left it disabled (state: {state}).")
        } else {
            format!("{name} reloaded, but Chromium left it disabled.")
        };
        return Err(didnt(reason));
    }
    let id = after
        .get("id")
        .filter(|v| !v.is_null())
        .or_else(|| before.get("id").filter(|v| !v.is_null()))
        .cloned()
        .unwrap_or_else(|| json!(""));
    Ok(json!({
        "ok": true,
        "id": id,
        "name": name,
        "enabled": now_enabled,
        "state": state,
    }))
}

pub(super) async fn execute(
    t: EngineTarget,
    weak: Weak<AppCoordinator>,
    connection: u64,
    id_param: Value,
) -> Result<Value, ControlError> {
    let before = extension_of(&t, &id_param).await?;
    let name = name_of(&before);
    let id = before["id"].as_str().unwrap_or_default().to_owned();
    {
        let c = still_serving(&weak, connection)?;
        if !now(&c).profiles.contains_key(&t.profile) {
            return Err(no_window(format!(
                "Profile {} closed before Ardia made the change, so nothing changed.",
                t.profile
            )));
        }
    }
    if let Err(err) = Services::new(t.engine.as_ref(), &t.dir)
        .extensions()
        .reload(&id)
        .await
    {
        let detail = sites::refusal_detail(&err);
        return Err(didnt(format!("{name} didn't reload{detail}.")));
    }
    if let Some(c) = weak.upgrade() {
        c.refresh_extension_settings(Some(&t.dir));
    }
    let list = fresh(t.engine.clone(), t.dir.clone()).await.map_err(|e| {
        failed(format!(
            "Ardia couldn't read the profile's extensions from Chromium after reloading {name}: {}",
            e.message
        ))
    })?;
    let after = list
        .into_iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id.as_str()));
    verify_post_reload(&before, after.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_unpacked_extension_left_disabled_fails_with_developer_mode_hint() {
        let before_location = json!({
            "id": "ext-1",
            "name": "Dev Ext",
            "enabled": true,
            "state": "ENABLED",
            "location": "UNPACKED",
        });
        let after_disabled = json!({
            "id": "ext-1",
            "name": "Dev Ext",
            "enabled": false,
            "state": "DISABLED",
            "location": "UNPACKED",
        });
        let err = verify_post_reload(&before_location, Some(&after_disabled)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("unpacked"), "{}", err.message);
        assert!(err.message.contains("Developer Mode"), "{}", err.message);

        let before_path_only = json!({
            "id": "ext-2",
            "name": "Path Ext",
            "enabled": true,
            "path": "/tmp/path-ext",
        });
        let after_path_disabled = json!({
            "id": "ext-2",
            "name": "Path Ext",
            "enabled": false,
        });
        let err = verify_post_reload(&before_path_only, Some(&after_path_disabled)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("unpacked"), "{}", err.message);
        assert!(err.message.contains("Developer Mode"), "{}", err.message);
    }

    #[test]
    fn enabled_extension_disabled_by_policy_terminated_contradictory_or_missing_fails() {
        let before = json!({
            "id": "ext-3",
            "name": "Store Ext",
            "enabled": true,
            "state": "ENABLED",
            "location": "FROM_STORE",
        });
        let policy = json!({
            "id": "ext-3",
            "name": "Store Ext",
            "enabled": false,
            "state": "DISABLED",
            "blockedByPolicy": true,
        });
        let err = verify_post_reload(&before, Some(&policy)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("policy"), "{}", err.message);

        let terminated = json!({
            "id": "ext-3",
            "name": "Store Ext",
            "enabled": false,
            "state": "TERMINATED",
        });
        let err = verify_post_reload(&before, Some(&terminated)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("TERMINATED"), "{}", err.message);

        let contradictory = json!({
            "id": "ext-3",
            "name": "Store Ext",
            "enabled": true,
            "state": "DISABLED",
        });
        let err = verify_post_reload(&before, Some(&contradictory)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("disabled"), "{}", err.message);

        let disabled = json!({
            "id": "ext-3",
            "name": "Store Ext",
            "enabled": false,
            "state": "DISABLED",
        });
        let err = verify_post_reload(&before, Some(&disabled)).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(err.message.contains("left it disabled."), "{}", err.message);

        let err = verify_post_reload(&before, None).unwrap_err();
        assert_eq!(err.code, "failed");
        assert!(
            err.message.contains("wasn't in the profile's extensions"),
            "{}",
            err.message
        );
    }

    #[test]
    fn enabled_and_already_disabled_post_reload_outcomes_report_state() {
        let enabled_before = json!({
            "id": "ext-ok",
            "name": "Ok Ext",
            "enabled": true,
            "state": "ENABLED",
        });
        let enabled_after = json!({
            "id": "ext-ok",
            "name": "Ok Ext",
            "enabled": true,
            "state": "ENABLED",
        });
        assert_eq!(
            verify_post_reload(&enabled_before, Some(&enabled_after)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-ok",
                "name": "Ok Ext",
                "enabled": true,
                "state": "ENABLED",
            })
        );
        let enabled_no_state = json!({
            "id": "ext-ok",
            "name": "Ok Ext",
            "enabled": true,
        });
        assert_eq!(
            verify_post_reload(&enabled_before, Some(&enabled_no_state)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-ok",
                "name": "Ok Ext",
                "enabled": true,
                "state": "ENABLED",
            })
        );

        let disabled_unpacked = json!({
            "id": "ext-off",
            "name": "Off Ext",
            "enabled": false,
            "state": "DISABLED",
            "location": "UNPACKED",
        });
        assert_eq!(
            verify_post_reload(&disabled_unpacked, Some(&disabled_unpacked)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-off",
                "name": "Off Ext",
                "enabled": false,
                "state": "DISABLED",
            })
        );
        let disabled_store = json!({
            "id": "ext-store-off",
            "name": "Store Off",
            "enabled": false,
            "state": "DISABLED",
            "location": "FROM_STORE",
        });
        assert_eq!(
            verify_post_reload(&disabled_store, Some(&disabled_store)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-store-off",
                "name": "Store Off",
                "enabled": false,
                "state": "DISABLED",
            })
        );
        let disabled_contradictory = json!({
            "id": "ext-store-off",
            "name": "Store Off",
            "enabled": false,
            "state": "ENABLED",
        });
        assert_eq!(
            verify_post_reload(&disabled_store, Some(&disabled_contradictory)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-store-off",
                "name": "Store Off",
                "enabled": false,
                "state": "DISABLED",
            })
        );
        let turned_on = json!({
            "id": "ext-off",
            "name": "Off Ext",
            "enabled": true,
            "state": "ENABLED",
        });
        assert_eq!(
            verify_post_reload(&disabled_unpacked, Some(&turned_on)).unwrap(),
            json!({
                "ok": true,
                "id": "ext-off",
                "name": "Off Ext",
                "enabled": true,
                "state": "ENABLED",
            })
        );
        assert_eq!(
            verify_post_reload(&enabled_before, Some(&json!({ "enabled": true }))).unwrap(),
            json!({
                "ok": true,
                "id": "ext-ok",
                "name": "Ok Ext",
                "enabled": true,
                "state": "ENABLED",
            })
        );
    }
}
