use std::time::Duration;

use serde_json::{Value, json};

use super::kit::{bad, failed, later, refused};
use super::table::{Done, SocketMethod, method};
use crate::coordinator::AppCoordinator;
use crate::plugins::v3::{Installer, OfficialInstall, install_in_background, official, safe_mode};

const INSTALL_WAIT: Duration =
    crate::plugins::official::DEADLINE.saturating_add(Duration::from_secs(30));

pub const METHODS: &[SocketMethod] = &[method! {
    "plugins.installOfficial", true, Later(install_official) wait Some(INSTALL_WAIT), "{name}",
    "Install an official plugin by its catalog name. A new copy stays off until enabled in Settings › Plugins.",
    json!({
        "type": "object",
        "properties": {"name": {"type": "string", "pattern": "^[a-z0-9][a-z0-9-]{0,39}$"}},
        "required": ["name"],
        "additionalProperties": false
    }),
}];

fn install_official(c: &AppCoordinator, connection: u64, params: Value, done: Done) {
    let Some(manager) = c.plugins_v3() else {
        return done(Err(refused("The plugin manager isn't available.")));
    };
    let name = params["name"].as_str().unwrap_or_default();
    let catalog = manager.official_catalog();
    let Some(entry) = official::entry(&catalog, name) else {
        return done(Err(bad(official::NOT_IN_CATALOG)));
    };
    if !entry.v3 || entry.url.is_none() || entry.file.is_none() {
        return done(Err(refused(official::NOT_FOR_PLATFORM)));
    }
    if manager.commands_paused() {
        return done(Err(refused(safe_mode::SAFE_MODE_ON)));
    }
    let Some(cancel) = manager.try_begin_official_install(name, Installer::Control) else {
        return done(Err(refused("This plugin is already being installed.")));
    };
    let request = crate::request_ticket::ControlRequest::capture(c, connection);
    let delivery = install_in_background(&manager, name, OfficialInstall::Control(request), cancel);
    later(c, done, async move {
        delivery
            .await
            .map_err(|_| failed("The plugin installer stopped. Try again."))?
            .map_err(failed)?;
        Ok(json!({"name": params["name"]}))
    });
}
