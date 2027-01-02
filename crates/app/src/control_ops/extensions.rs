mod sites;

use std::sync::Arc;

use engine::{BrowserEngine, Services};
use serde_json::{Value, json};
use state::extension_rules::ExtensionInstallSource;
use state::platform_copy::EXTENSION_FOLDER_STAYS;

use super::kit::{
    EngineTarget, ask_for_caller, bad, didnt, engine_target, failed, later, no_window, now,
    or_done, refused, shown,
};
use super::schema;
use super::table::{Done, SocketMethod, method};
use super::targets::Serving;
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;

const NO_FOLDER_INSTALLS: &str = "installing an unpacked folder from the socket isn't supported; use Settings › Extensions › Load Unpacked";

fn flag(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn name_of(row: &Value) -> String {
    row.get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .or_else(|| row.get("id").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

fn site_access(row: &Value) -> Value {
    row.get("siteAccess")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_owned()))
        .unwrap_or(Value::Null)
}

fn row(x: &Value) -> Value {
    let field = |k: &str, fallback: Value| x.get(k).cloned().unwrap_or(fallback);
    json!({
        "id": field("id", json!("")),
        "name": name_of(x),
        "version": field("version", json!("")),
        "description": field("description", json!("")),
        "enabled": flag(x, "enabled"),
        "state": field("state", json!(if flag(x, "enabled") { "ENABLED" } else { "DISABLED" })),
        "pinned": flag(x, "pinned"),
        "permissions": field("permissions", json!([])),
        "siteAccess": site_access(x),
        "sites": field("sites", json!([])),
        "incognito": flag(x, "incognito"),
        "fileAccess": flag(x, "fileAccess"),
        "mayModify": flag(x, "mayModify"),
        "blockedByPolicy": flag(x, "blockedByPolicy"),
        "optionsUrl": field("optionsUrl", Value::Null),
        "errors": field("errors", json!([])),
    })
}

async fn fresh(engine: Arc<dyn BrowserEngine>, dir: String) -> Result<Vec<Value>, ControlError> {
    let reply = Services::new(engine.as_ref(), &dir)
        .extensions()
        .list()
        .await
        .map_err(|e| {
            failed(format!(
                "Ardia couldn't read the profile's extensions from Chromium: {e}"
            ))
        })?;
    Ok(reply
        .get("extensions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

async fn extension_of(t: &EngineTarget, id: &Value) -> Result<Value, ControlError> {
    fresh(t.engine.clone(), t.dir.clone())
        .await?
        .into_iter()
        .find(|x| x.get("id") == Some(id))
        .ok_or_else(|| {
            no_window(format!(
                "There's no extension {} in that profile.",
                shown(Some(id))
            ))
        })
}

fn modifiable(x: &Value) -> Result<(), ControlError> {
    if flag(x, "mayModify") {
        return Ok(());
    }
    Err(refused(format!(
        "{} is installed by policy, so it can't be changed.",
        name_of(x)
    )))
}

fn still_serving(
    c: &std::sync::Weak<AppCoordinator>,
    connection: u64,
) -> Result<Arc<AppCoordinator>, ControlError> {
    let c = c
        .upgrade()
        .ok_or_else(|| failed(crate::ipc::LEFT_BEFORE_ANSWER))?;
    if connection != 0 && (!c.program_control_on() || !c.control_connection_live(connection)) {
        return Err(failed(super::kit::STOPPED));
    }
    Ok(c)
}

fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    later(c, done, async move {
        Ok(Value::Array(
            fresh(t.engine.clone(), t.dir.clone())
                .await?
                .iter()
                .map(row)
                .collect(),
        ))
    });
}

fn set_enabled(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    let weak = c.weak();
    later(c, done, async move {
        let x = extension_of(&t, &p["id"]).await?;
        modifiable(&x)?;
        let c = still_serving(&weak, connection)?;
        let on = p["enabled"].as_bool().unwrap_or(false);
        let id = x["id"].as_str().unwrap_or_default().to_owned();
        Services::new(t.engine.as_ref(), &t.dir)
            .extensions()
            .set_enabled(&id, on)
            .await
            .map_err(|e| failed(e.to_string()))?;
        c.refresh_extension_settings(Some(&t.dir));
        let after = extension_of(&t, &p["id"]).await.ok();
        let took = after.as_ref().is_some_and(|a| flag(a, "enabled") == on);
        if !took {
            return Err(didnt(format!(
                "{} isn't {}.",
                name_of(&x),
                if on { "on" } else { "off" }
            )));
        }
        Ok(row(&after.unwrap_or_default()))
    });
}

fn set_pinned(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    let weak = c.weak();
    later(c, done, async move {
        let x = extension_of(&t, &p["id"]).await?;
        let c = still_serving(&weak, connection)?;
        let pinned = p["pinned"].as_bool().unwrap_or(false);
        let id = x["id"].as_str().unwrap_or_default().to_owned();
        let window = now(&c)
            .focus_order
            .iter()
            .chain(now(&c).window_order.iter())
            .find(|w| {
                now(&c).window(w.as_str()).is_some_and(|w| {
                    w.profile_id == t.profile || w.profile_id.incognito_original() == t.profile
                })
            })
            .cloned();
        let configured = match window {
            Some(window) => {
                c.pin_extension(&window, &id, pinned);
                Ok(())
            }
            None => Services::new(t.engine.as_ref(), &t.dir)
                .extensions()
                .configure(&id, json!({ "pinned": pinned }))
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
        };
        let after = extension_of(&t, &p["id"]).await.ok();
        let took =
            configured.is_ok() && after.as_ref().is_some_and(|a| flag(a, "pinned") == pinned);
        if !took {
            return Err(didnt(format!(
                "{} isn't {}.",
                name_of(&x),
                if pinned { "pinned" } else { "unpinned" }
            )));
        }
        Ok(row(&after.unwrap_or_default()))
    });
}

fn reload(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    let weak = c.weak();
    later(c, done, async move {
        let x = extension_of(&t, &p["id"]).await?;
        still_serving(&weak, connection)?;
        let id = x["id"].as_str().unwrap_or_default().to_owned();
        let reloaded = Services::new(t.engine.as_ref(), &t.dir)
            .extensions()
            .reload(&id)
            .await;
        if reloaded.is_err() {
            return Err(didnt(format!("{} didn't reload.", name_of(&x))));
        }
        Ok(json!({ "ok": true }))
    });
}

fn uninstall_confirmation(row: &Value) -> ui::host::Confirmation {
    let message =
        if ExtensionInstallSource::from_engine_row(row) == ExtensionInstallSource::Unpacked {
            EXTENSION_FOLDER_STAYS
        } else {
            "Its data and settings will be removed too."
        };
    ui::host::Confirmation {
        title: format!("Remove “{}”?", name_of(row)),
        message: message.to_owned(),
        confirm: "Remove".into(),
        destructive: true,
    }
}

fn uninstall(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    let serving = Serving::new(c, connection, "extensions.uninstall");
    let weak = c.weak();
    later(c, done, async move {
        let x = extension_of(&t, &p["id"]).await?;
        modifiable(&x)?;
        let c = still_serving(&weak, connection)?;
        let Some(window) = crate::ipc::control_window(&now(&c)) else {
            return Err(refused(format!(
                "{} wasn't removed: Ardia asks the user first, and no window is open to ask in.",
                name_of(&x)
            )));
        };
        if !c.a_person_can_see_questions() {
            return Err(super::kit::unseen(format!(
                "{} wasn't removed",
                name_of(&x)
            )));
        }
        drop(c);
        let question = uninstall_confirmation(&x);
        let unseen_outcome = format!("{} wasn't removed", name_of(&x));
        let (c, yes) = ask_for_caller(&serving, &window, question, unseen_outcome).await?;
        if yes {
            let _write = crate::request_ticket::admit_write()?;
            let id = x["id"].as_str().unwrap_or_default().to_owned();
            if c.service_profile_dir(&t.profile).as_ref() != Some(&t.dir) {
                return Err(didnt(
                    "The extension's profile changed while the question was open.",
                ));
            }
            c.close_extension_views(&t.profile, &id);
            let _ = Services::new(t.engine.as_ref(), &t.dir)
                .extensions()
                .uninstall(&id)
                .await;
            c.refresh_toolbar_extensions(Some(&t.dir));
        }
        let removed = !fresh(t.engine.clone(), t.dir.clone())
            .await?
            .iter()
            .any(|e| e.get("id") == x.get("id"));
        Ok(json!({ "removed": removed }))
    });
}

fn install(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    if p.get("folder").is_some() {
        return done(Err(refused(NO_FOLDER_INSTALLS)));
    }
    let Some(typed) = p.get("webStore").and_then(Value::as_str) else {
        return done(Err(bad(
            "extensions.install takes webStore, a Chrome Web Store link or extension id.",
        )));
    };
    let Some(id) = state::extension_rules::web_store_extension_id(typed) else {
        return done(Err(bad(
            "webStore is a Chrome Web Store link or extension id.",
        )));
    };
    let t = or_done!(engine_target(c, &p), done);
    let weak = c.weak();
    later(c, done, async move {
        let already = fresh(t.engine.clone(), t.dir.clone())
            .await?
            .into_iter()
            .find(|x| x["id"] == id.as_str());
        let c = still_serving(&weak, connection)?;
        if !now(&c).profiles.contains_key(&t.profile) {
            return Err(no_window(format!(
                "Profile {} closed before Ardia made the change, so nothing changed.",
                t.profile
            )));
        }
        if let Some(x) = already {
            return Ok(json!({
                "waiting": false,
                "installed": true,
                "extensions": [{ "id": x["id"], "name": name_of(&x), "version": x.get("version").cloned().unwrap_or(json!("")) }],
            }));
        }
        c.open_in_extension_profile(
            &t.profile,
            &[state::extension_rules::web_store_detail_url(&id)],
        );
        Ok(json!({ "waiting": true, "id": id }))
    });
}

fn site_access_state(choice: &str) -> &'static str {
    match choice {
        "allSites" => "ON_ALL_SITES",
        "specificSites" => "ON_SPECIFIC_SITES",
        _ => "ON_CLICK",
    }
}

fn configure(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let grant_site = or_done!(
        p.get("grantSite")
            .and_then(Value::as_str)
            .map(|site| sites::extension_site_arg(site, "grantSite"))
            .transpose(),
        done
    );
    let revoke_site = or_done!(
        p.get("revokeSite")
            .and_then(Value::as_str)
            .map(|site| sites::extension_site_arg(site, "revokeSite"))
            .transpose(),
        done
    );
    let requested_access = p.get("siteAccess").and_then(Value::as_str);
    if grant_site.is_some() && revoke_site.is_some() {
        return done(Err(bad("Grant or revoke one site at a time.")));
    }
    if requested_access == Some("specificSites") && grant_site.is_none() {
        return done(Err(bad("siteAccess specificSites requires grantSite.")));
    }
    if grant_site.is_some() && matches!(requested_access, Some(other) if other != "specificSites") {
        return done(Err(bad(
            "grantSite only pairs with siteAccess specificSites.",
        )));
    }
    if revoke_site.is_some() && requested_access.is_some() {
        return done(Err(bad("revokeSite cannot be combined with siteAccess.")));
    }
    let requested_access = requested_access.map(str::to_owned);
    let t = or_done!(engine_target(c, &p), done);
    let weak = c.weak();
    later(c, done, async move {
        let x = extension_of(&t, &p["id"]).await?;
        let name = name_of(&x);
        if !flag(&x, "mayModify") {
            return Err(refused(format!(
                "{name} is installed by policy, so it can't be changed."
            )));
        }
        let (what, options) = if let Some(site) = grant_site {
            if site_access(&x).is_null() {
                return Err(refused(format!(
                    "{name} asks for no site access, so there's nothing to choose."
                )));
            }
            (
                "grantSite",
                json!({ "siteAccess": "specificSites", "grantSite": site }),
            )
        } else if let Some(site) = revoke_site {
            if let Some(problem) = sites::revoke_problem(
                &name,
                &x,
                &site,
                site_access(&x).as_str(),
                site_access_state("specificSites"),
            ) {
                return Err(refused(problem));
            }
            ("revokeSite", json!({ "revokeSite": site }))
        } else if let Some(access) = requested_access {
            if site_access(&x).is_null() {
                return Err(refused(format!(
                    "{name} asks for no site access, so there's nothing to choose."
                )));
            }
            ("siteAccess", json!({ "siteAccess": access }))
        } else if let Some(on) = p.get("incognito").and_then(Value::as_bool) {
            let Some(allowed) = x.get("incognitoAllowed").and_then(Value::as_bool) else {
                return Err(refused(format!(
                    "Ardia can't confirm incognito eligibility for {name}, so Allow in Incognito stays as it is."
                )));
            };
            if x.get("path")
                .and_then(Value::as_str)
                .is_some_and(|p| !p.is_empty())
            {
                return Err(refused(format!(
                    "Allow in Incognito for {name}, an unpacked extension, needs engine support: Chromium doesn't report whether the loaded copy may run there."
                )));
            }
            if on && !allowed {
                return Err(refused(format!(
                    "{name} says it can't run in Incognito, so Allow in Incognito can't turn on."
                )));
            }
            ("incognito", json!({ "incognito": on }))
        } else {
            let on = p
                .get("userScripts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !flag(&x, "userScriptsAvailable") {
                return Err(refused(format!("{name} doesn't use user scripts.")));
            }
            ("userScripts", json!({ "userScripts": on }))
        };
        let c = still_serving(&weak, connection)?;
        if !now(&c).profiles.contains_key(&t.profile) {
            return Err(no_window(format!(
                "Profile {} closed before Ardia made the change, so nothing changed.",
                t.profile
            )));
        }
        let id = x["id"].as_str().unwrap_or_default().to_owned();
        if let Err(err) = Services::new(t.engine.as_ref(), &t.dir)
            .extensions()
            .configure(&id, options.clone())
            .await
        {
            let detail = sites::refusal_detail(&err);
            return Err(failed(format!(
                "Ardia didn't do that: Chromium refused {name}'s {what} change{detail}, so nothing changed."
            )));
        }
        c.refresh_extension_settings(Some(&t.dir));
        let list = fresh(t.engine.clone(), t.dir.clone()).await.map_err(|e| {
            failed(format!(
                "Ardia couldn't read the profile's extensions from Chromium after the change: {}",
                e.message
            ))
        })?;
        let Some(after) = list.into_iter().find(|e| e["id"] == id.as_str()) else {
            return Err(failed(format!(
                "Ardia didn't do that: {name} wasn't in the profile's extensions when Ardia read them back after the change."
            )));
        };
        let sites = sites::site_list(&after);
        let took = match what {
            "incognito" => after["incognito"] == options["incognito"],
            "userScripts" => {
                flag(&after, "userScripts") == options["userScripts"].as_bool().unwrap_or(false)
            }
            _ => sites::site_change_took(
                what,
                &options,
                site_access(&after).as_str(),
                &sites,
                site_access_state,
            ),
        };
        if !took {
            let shown_sites = if sites.is_empty() {
                "no sites".to_owned()
            } else {
                sites.join(", ")
            };
            return Err(failed(format!(
                "Ardia didn't do that: Chromium didn't leave {name}'s {what} as asked ({}, {shown_sites}, incognito {}).",
                after
                    .get("siteAccess")
                    .and_then(Value::as_str)
                    .unwrap_or("no site access"),
                flag(&after, "incognito")
            )));
        }
        Ok(json!({
            "id": after["id"],
            "name": name_of(&after),
            "incognito": flag(&after, "incognito"),
            "userScripts": flag(&after, "userScripts"),
            "siteAccess": site_access(&after),
            "sites": sites,
        }))
    });
}

fn configure_params() -> Value {
    let mut params = schema::obj(
        json!({
            "profile": schema::profile(),
            "id": schema::id("An extension id from extensions.list"),
            "siteAccess": schema::one_of(
                &["allSites", "specificSites", "onClick"],
                "Which sites it can read and change: allSites, onClick, or specificSites paired with grantSite",
            ),
            "grantSite": schema::text("A site or host pattern to grant; sets siteAccess to specificSites"),
            "revokeSite": schema::text("A site or host pattern to revoke when set to specificSites"),
            "incognito": schema::bool("Allow in Incognito"),
            "userScripts": schema::bool("Allow User Scripts")
        }),
        &["id"],
    );
    let variant = |extra: &[(&str, Value)], required: &[&str]| {
        let mut form = extension_params();
        for (key, value) in extra {
            form["properties"][*key] = value.clone();
        }
        form["required"] = json!(required);
        form
    };
    let grant = ("grantSite", params["properties"]["grantSite"].clone());
    let revoke = ("revokeSite", params["properties"]["revokeSite"].clone());
    let incognito = ("incognito", params["properties"]["incognito"].clone());
    let user_scripts = ("userScripts", params["properties"]["userScripts"].clone());
    params["anyOf"] = json!([
        variant(
            &[(
                "siteAccess",
                schema::one_of(
                    &["allSites", "onClick"],
                    "Which sites it can read and change: allSites or onClick",
                ),
            )],
            &["id", "siteAccess"],
        ),
        variant(
            &[
                (
                    "siteAccess",
                    schema::one_of(&["specificSites"], "Grant a specific site with grantSite"),
                ),
                grant.clone(),
            ],
            &["id", "siteAccess", "grantSite"],
        ),
        variant(&[grant], &["id", "grantSite"]),
        variant(&[revoke], &["id", "revokeSite"]),
        variant(&[incognito], &["id", "incognito"]),
        variant(&[user_scripts], &["id", "userScripts"]),
    ]);
    params
}

fn extension_params() -> Value {
    schema::obj(
        json!({
            "profile": schema::profile(),
            "id": schema::id("An extension id from extensions.list")
        }),
        &["id"],
    )
}

pub const METHODS: &[SocketMethod] = &[
    method! {
        "extensions.list", false, Later(list), "[extension]",
        "A profile's extensions",
        schema::optional_profile()
    },
    method! {
        "extensions.setEnabled", true, Later(set_enabled), "extension",
        "Turn an extension on or off",
        schema::obj(json!({
            "profile": schema::profile(),
            "id": schema::id("An extension id from extensions.list"),
            "enabled": schema::bool("On or off")
        }), &["id", "enabled"])
    },
    method! {
        "extensions.setPinned", true, Later(set_pinned), "extension",
        "Show or hide an extension in the toolbar",
        schema::obj(json!({
            "profile": schema::profile(),
            "id": schema::id("An extension id from extensions.list"),
            "pinned": schema::bool("In the toolbar")
        }), &["id", "pinned"])
    },
    method! {
        "extensions.reload", true, Later(reload), "{ok}",
        "Reload an extension",
        extension_params()
    },
    method! {
        "extensions.uninstall", true, Later(uninstall) wait Some(super::table::A_PERSON_ANSWERS), "{removed}",
        "Remove an extension; Ardia asks the user to confirm first",
        extension_params()
    },
    method! {
        "extensions.install", true, Later(install), "{waiting, id} | {installed, extensions}",
        "Add an extension from the Chrome Web Store, as Settings › Profiles › Extensions does: opens its store page, where the user adds it ({waiting}), or answers {installed} when it's already there. An unpacked folder is refused; Settings › Extensions › Load Unpacked adds one",
        schema::obj(json!({
            "profile": schema::profile(),
            "webStore": schema::text("A Chrome Web Store link or extension id"),
            "folder": schema::text("Refused: unpacked folders install from Settings only")
        }), &[])
    },
    method! {
        "extensions.configure", true, Later(configure), "{id, name, incognito, userScripts, siteAccess, sites}",
        "Change exactly one of an extension's settings per call, as its page in Settings does: site access (allSites, onClick, or specificSites with grantSite), grantSite, revokeSite, Allow in Incognito or Allow User Scripts; a request with none or an invalid combination fails validation",
        configure_params()
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use state::platform_copy::{Platform, extension_folder_stays};

    #[test]
    fn unpacked_uninstall_confirmation_uses_platform_copy() {
        let rows = [
            json!({ "id": "ext-1", "name": "Dev Ext", "location": "UNPACKED" }),
            json!({ "id": "ext-2", "name": "Path Ext", "path": "/tmp/path-ext" }),
        ];
        for row in &rows {
            let question = uninstall_confirmation(row);
            assert_eq!(question.title, format!("Remove “{}”?", name_of(row)));
            assert_eq!(
                question.message,
                extension_folder_stays(Platform::current())
            );
            assert_eq!(question.message, EXTENSION_FOLDER_STAYS);
            assert_eq!(question.confirm, "Remove");
            assert!(question.destructive);
        }
        assert_eq!(
            extension_folder_stays(Platform::Mac),
            "The extension's folder stays on your Mac."
        );
        assert_eq!(
            extension_folder_stays(Platform::Windows),
            "The extension's folder stays on your computer."
        );
        assert_eq!(
            extension_folder_stays(Platform::Linux),
            "The extension's folder stays on your computer."
        );
    }

    #[test]
    fn store_uninstall_confirmation_warns_about_data_removal_on_every_platform() {
        let rows = [
            json!({ "id": "ext-3", "name": "Store Ext", "location": "FROM_STORE" }),
            json!({ "id": "ext-4", "name": "Other Ext" }),
        ];
        for row in &rows {
            let question = uninstall_confirmation(row);
            assert_eq!(question.title, format!("Remove “{}”?", name_of(row)));
            assert_eq!(
                question.message,
                "Its data and settings will be removed too."
            );
            assert_eq!(question.confirm, "Remove");
            assert!(question.destructive);
        }
    }

    #[test]
    fn row_exposes_site_access_modes_and_null_fallback() {
        for mode in ["ON_ALL_SITES", "ON_SPECIFIC_SITES", "ON_CLICK"] {
            let out = row(&json!({ "id": "ext-a", "siteAccess": mode }));
            assert_eq!(out["siteAccess"], json!(mode));
        }
        assert_eq!(row(&json!({ "id": "ext-b" }))["siteAccess"], Value::Null);
        assert_eq!(
            row(&json!({ "id": "ext-c", "siteAccess": Value::Null }))["siteAccess"],
            Value::Null
        );
        assert_eq!(
            row(&json!({ "id": "ext-d", "siteAccess": "" }))["siteAccess"],
            Value::Null
        );
        assert_eq!(
            row(&json!({ "id": "ext-e", "siteAccess": 42 }))["siteAccess"],
            Value::Null
        );
        assert_eq!(site_access_state("allSites"), "ON_ALL_SITES");
        assert_eq!(site_access_state("specificSites"), "ON_SPECIFIC_SITES");
        assert_eq!(site_access_state("onClick"), "ON_CLICK");
    }

    #[test]
    fn configure_params_accepts_specific_sites_with_grant_and_site_ops_and_rejects_invalid_combos()
    {
        let params = configure_params();
        let valid = [
            json!({ "id": "ext-a", "siteAccess": "allSites" }),
            json!({ "id": "ext-a", "siteAccess": "onClick" }),
            json!({ "id": "ext-a", "siteAccess": "specificSites", "grantSite": "https://example.com/*" }),
            json!({ "id": "ext-a", "grantSite": "example.com" }),
            json!({ "id": "ext-a", "revokeSite": "example.com" }),
            json!({ "id": "ext-a", "incognito": true }),
            json!({ "id": "ext-a", "userScripts": false }),
        ];
        for body in valid {
            assert_eq!(
                schema::schema_problem(&params, &body, "params"),
                None,
                "{body}"
            );
        }
        let invalid = [
            json!({ "id": "ext-a" }),
            json!({ "id": "ext-a", "siteAccess": "specificSites" }),
            json!({ "id": "ext-a", "siteAccess": "allSites", "grantSite": "example.com" }),
            json!({ "id": "ext-a", "siteAccess": "onClick", "grantSite": "example.com" }),
            json!({ "id": "ext-a", "siteAccess": "specificSites", "revokeSite": "example.com" }),
            json!({ "id": "ext-a", "grantSite": "a.com", "revokeSite": "b.com" }),
            json!({ "id": "ext-a", "grantSite": "a.com", "incognito": true }),
            json!({ "id": "ext-a", "revokeSite": "a.com", "userScripts": true }),
        ];
        for body in invalid {
            assert!(
                schema::schema_problem(&params, &body, "params").is_some(),
                "expected invalid: {body}"
            );
        }
    }

    #[test]
    fn extension_site_arg_normalizes_valid_patterns_and_rejects_untrusted_inputs() {
        let valid = [
            ("example.com", "*://example.com/*"),
            ("  Example.COM/ ", "*://example.com/*"),
            ("https://example.com/*", "https://example.com/*"),
            ("*://*.example.com/*", "*://*.example.com/*"),
            ("http://example.com:8080/", "http://example.com:8080/*"),
            ("https://[::1]:8443/*", "https://[::1]:8443/*"),
        ];
        for (input, expected) in valid {
            assert_eq!(
                sites::extension_site_arg(input, "grantSite").unwrap(),
                expected,
                "{input}"
            );
        }
        let invalid = [
            "",
            "   ",
            "<all_urls>",
            "*://*/*",
            "*://*.com/*",
            "*://example.com:8080/*",
            "file:///etc/passwd",
            "ftp://example.com/*",
            "https://example.com/admin",
            "https://example.com/?q=1",
            "https://example.com/#hash",
            "https://example.com\\admin",
            "https://user@example.com/*",
            "https://example.com\n",
            "*://https://example.com/*",
            "https://example.com/https://evil.com",
            "https://..example.com/*",
        ];
        for input in invalid {
            assert!(
                sites::extension_site_arg(input, "grantSite").is_err(),
                "expected invalid: {input:?}"
            );
        }
        let oversized = format!("https://{}.com/*", "a".repeat(2049));
        assert!(sites::extension_site_arg(&oversized, "grantSite").is_err());
    }

    #[test]
    fn site_coverage_and_overlap_handle_schemes_wildcards_and_ports() {
        assert!(sites::site_covers(
            "*://example.com/*",
            "https://example.com/*"
        ));
        assert!(!sites::site_covers(
            "https://example.com/*",
            "*://example.com/*"
        ));
        assert!(sites::site_covers(
            "https://example.com/*",
            "https://example.com:8080/*"
        ));
        assert!(!sites::site_covers(
            "https://example.com:8080/*",
            "https://example.com/*"
        ));
        assert!(!sites::site_covers(
            "https://example.com:8080/*",
            "https://example.com:9090/*"
        ));
        assert!(sites::site_covers(
            "*://*.example.com/*",
            "https://a.b.example.com/*"
        ));
        assert!(!sites::site_covers(
            "https://sub.example.com/*",
            "*://*.example.com/*"
        ));
        assert!(sites::site_covers("*://*/*", "https://example.com/*"));
        assert!(!sites::site_covers("https://example.com/*", "*://*/*"));
        assert!(!sites::site_covers("<all_urls>", "<all_urls>"));
        assert!(!sites::site_covers("not-a-pattern", "not-a-pattern"));

        assert!(sites::site_overlaps(
            "https://*.example.com/*",
            "*://foo.example.com/*"
        ));
        assert!(sites::site_overlaps(
            "https://*.example.com/*",
            "*://sub.example.com/*"
        ));
        assert!(sites::site_overlaps(
            "https://example.com/*",
            "*://example.com:8080/*"
        ));
        assert!(!sites::site_overlaps(
            "http://example.com/*",
            "https://example.com/*"
        ));
        assert!(!sites::site_overlaps(
            "https://example.com:8080/*",
            "https://example.com:9090/*"
        ));
        assert!(!sites::site_overlaps(
            "https://badexample.com/*",
            "*://*.example.com/*"
        ));
        assert!(sites::site_overlaps("<all_urls>", "<all_urls>"));
        assert!(!sites::site_overlaps("<all_urls>", "https://example.com/*"));
    }

    #[test]
    fn grant_readback_requires_one_way_coverage() {
        assert!(sites::site_change_took(
            "grantSite",
            &json!({ "grantSite": "https://example.com:8080/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["https://example.com/*".to_owned()],
            site_access_state,
        ));
        assert!(sites::site_change_took(
            "grantSite",
            &json!({ "grantSite": "https://example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["*://example.com/*".to_owned()],
            site_access_state,
        ));
        assert!(!sites::site_change_took(
            "grantSite",
            &json!({ "grantSite": "https://example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["https://example.com:8080/*".to_owned()],
            site_access_state,
        ));
        assert!(!sites::site_change_took(
            "grantSite",
            &json!({ "grantSite": "*://*.example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["https://sub.example.com/*".to_owned()],
            site_access_state,
        ));
        assert!(!sites::site_change_took(
            "grantSite",
            &json!({ "grantSite": "*://example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["https://example.com/*".to_owned()],
            site_access_state,
        ));
    }

    #[test]
    fn revoke_refuses_overlapping_uncovered_grants_and_checks_overlap_on_readback() {
        let wild = json!({ "sites": ["*://*.example.com/*"] });
        assert_eq!(
            sites::overlapping_uncovered_grant(&wild, "https://sub.example.com/*").as_deref(),
            Some("*://*.example.com/*")
        );
        let problem = sites::revoke_problem(
            "Demo",
            &wild,
            "https://sub.example.com/*",
            Some("ON_SPECIFIC_SITES"),
            site_access_state("specificSites"),
        )
        .expect("refused");
        assert!(problem.contains("*://*.example.com/*"), "{problem}");
        assert_eq!(
            sites::revoke_problem(
                "Demo",
                &wild,
                "*://*.example.com/*",
                Some("ON_SPECIFIC_SITES"),
                site_access_state("specificSites"),
            ),
            None
        );

        let cross_a = json!({ "sites": ["https://*.example.com/*"] });
        let cross_a_problem = sites::revoke_problem(
            "Demo",
            &cross_a,
            "*://foo.example.com/*",
            Some("ON_SPECIFIC_SITES"),
            site_access_state("specificSites"),
        )
        .expect("refused");
        assert!(
            cross_a_problem.contains("https://*.example.com/*"),
            "{cross_a_problem}"
        );

        let cross_b = json!({ "sites": ["https://*.example.com/*", "*://sub.example.com/*"] });
        let cross_b_problem = sites::revoke_problem(
            "Demo",
            &cross_b,
            "https://*.example.com/*",
            Some("ON_SPECIFIC_SITES"),
            site_access_state("specificSites"),
        )
        .expect("refused");
        assert!(
            cross_b_problem.contains("*://sub.example.com/*"),
            "{cross_b_problem}"
        );

        let portless = json!({ "sites": ["https://example.com/*"] });
        let port_problem = sites::revoke_problem(
            "Demo",
            &portless,
            "*://example.com:8080/*",
            Some("ON_SPECIFIC_SITES"),
            site_access_state("specificSites"),
        )
        .expect("refused");
        assert!(
            port_problem.contains("https://example.com/*"),
            "{port_problem}"
        );

        let sub_only = json!({ "sites": ["https://sub.example.com/*"] });
        assert_eq!(
            sites::revoke_problem(
                "Demo",
                &sub_only,
                "*://*.example.com/*",
                Some("ON_SPECIFIC_SITES"),
                site_access_state("specificSites"),
            ),
            None
        );

        let port_only = json!({ "sites": ["https://example.com:8080/*"] });
        assert_eq!(
            sites::revoke_problem(
                "Demo",
                &port_only,
                "https://example.com/*",
                Some("ON_SPECIFIC_SITES"),
                site_access_state("specificSites"),
            ),
            None
        );

        assert!(!sites::site_change_took(
            "revokeSite",
            &json!({ "revokeSite": "https://*.example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["*://sub.example.com/*".to_owned()],
            site_access_state,
        ));
        assert!(sites::site_change_took(
            "revokeSite",
            &json!({ "revokeSite": "https://*.example.com/*" }),
            Some("ON_SPECIFIC_SITES"),
            &["https://other.example/*".to_owned()],
            site_access_state,
        ));
    }
}
