use std::sync::Arc;

use ardia_shell::{HostModule, MountSpec, Signature};
use ardia_state::docks::{DockEdge, valid_panel_id};
use ardia_ui::chrome_slots::{Composition, SlotId, SlotPolicy, valid_panel_title};
use serde_json::{Map, Value, json};

use super::super::manifest::valid_entry;
use super::super::ui::{DockMount, SlotMount, UiOp, ViewMount};
use super::{PluginCtx, STOPPED, number_arg, options_arg, text_arg};

pub const MODULE: &str = "ardia/chrome";
pub const COMMAND: &str = "command";

pub fn policy(ctx: &PluginCtx) -> SlotPolicy {
    SlotPolicy {
        window_root: ctx.effective.window_root,
        ui_overrides: ctx.effective.ui_overrides,
    }
}

fn view_of(ctx: &Arc<PluginCtx>, options: &Map<String, Value>) -> Result<ViewMount, String> {
    let view = options
        .get("view")
        .and_then(Value::as_str)
        .filter(|view| valid_entry(view))
        .ok_or("view must be a relative .ts, .tsx, .js or .jsx path inside the plugin")?;
    let export = match options.get("export") {
        None => "default".to_owned(),
        Some(Value::String(name))
            if name == "default" || ardia_shell::host_module::is_identifier(name) =>
        {
            name.clone()
        }
        Some(_) => return Err("export must be a JavaScript export name".into()),
    };
    let runtime = ctx.runtime().ok_or(STOPPED)?;
    Ok(ViewMount {
        owner: ctx.owner(),
        runtime,
        spec: MountSpec::new(view)
            .export(export)
            .props(options.get("props").cloned().unwrap_or(json!({}))),
        live: Some(Arc::downgrade(ctx)),
    })
}

pub fn slot_mount(ctx: &Arc<PluginCtx>, options: &Map<String, Value>) -> Result<SlotMount, String> {
    let slot = options
        .get("slot")
        .and_then(Value::as_str)
        .and_then(SlotId::parse)
        .ok_or("slot must name a chrome slot like sidebar.footer")?;
    let mode = match options.get("mode") {
        None => Composition::Append,
        Some(value) => value
            .as_str()
            .and_then(Composition::parse)
            .ok_or("mode must be prepend, append, wrap or replace")?,
    };
    let priority = options
        .get("priority")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .clamp(-1000, 1000) as i32;
    Ok(SlotMount {
        view: view_of(ctx, options)?,
        slot,
        mode,
        priority,
        policy: policy(ctx),
    })
}

pub fn dock_mount(ctx: &Arc<PluginCtx>, options: &Map<String, Value>) -> Result<DockMount, String> {
    let id = options
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_panel_id(id))
        .ok_or("id must be 1 to 128 bytes with no spaces")?;
    let title = options
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty() && valid_panel_title(title))
        .ok_or("title must be 1 to 256 bytes")?;
    let edge = options
        .get("edge")
        .and_then(Value::as_str)
        .and_then(DockEdge::parse)
        .ok_or("edge must be left, right, top or bottom")?;
    Ok(DockMount {
        view: view_of(ctx, options)?,
        id: id.to_owned(),
        title: title.to_owned(),
        edge,
    })
}

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    let slot_ctx = Arc::clone(ctx);
    let dock_ctx = Arc::clone(ctx);
    let drop_ctx = Arc::clone(ctx);
    let commands_ctx = Arc::clone(ctx);
    let notify_ctx = Arc::clone(ctx);
    let settings_ctx = Arc::clone(ctx);
    HostModule::new(MODULE)
        .doc("Adds views to Ardia's chrome slots and dock rails, and shows notifications.")
        .sync_fn(
            "slots",
            Signature::new().returns("{ slot: string; layout: 'layers' | 'row' | 'column' }[]"),
            |_| {
                Ok(Value::Array(
                    SlotId::ALL
                        .iter()
                        .map(|slot| {
                            json!({
                                "slot": slot.as_str(),
                                "layout": if slot.layered() {
                                    "layers"
                                } else if slot.horizontal() {
                                    "row"
                                } else {
                                    "column"
                                }
                            })
                        })
                        .collect(),
                ))
            },
        )
        .async_fn(
            "registerSlot",
            Signature::new()
                .param(
                    "options",
                    "{ slot: string; mode?: \"prepend\" | \"append\" | \"wrap\" | \"replace\"; view: string; export?: string; props?: unknown; priority?: number }",
                )
                .returns("number"),
            move |args, responder| {
                if !slot_ctx.alive() {
                    return responder.reject(STOPPED);
                }
                match slot_mount(&slot_ctx, &options_arg(&args, 0)) {
                    Ok(mount) => slot_ctx
                        .ui
                        .send(UiOp::Slot(Box::new(mount), Some(responder))),
                    Err(problem) => responder.reject(problem),
                }
            },
        )
        .async_fn(
            "registerDock",
            Signature::new()
                .param(
                    "options",
                    "{ id: string; title: string; edge: \"left\" | \"right\" | \"top\" | \"bottom\"; view: string; export?: string; props?: unknown }",
                )
                .returns("number"),
            move |args, responder| {
                if !dock_ctx.alive() {
                    return responder.reject(STOPPED);
                }
                match dock_mount(&dock_ctx, &options_arg(&args, 0)) {
                    Ok(mount) => dock_ctx
                        .ui
                        .send(UiOp::Dock(Box::new(mount), Some(responder))),
                    Err(problem) => responder.reject(problem),
                }
            },
        )
        .async_fn(
            "unregister",
            Signature::new().param("handle", "number").returns("boolean"),
            move |args, responder| match number_arg(&args, 0, "handle") {
                Ok(handle) => drop_ctx.ui.send(UiOp::Unmount {
                    owner: drop_ctx.owner(),
                    handle,
                    reply: Some(responder),
                }),
                Err(problem) => responder.reject(problem),
            },
        )
        .sync_fn(
            "commands",
            Signature::new().returns("{ id: string; title: string }[]"),
            move |_| {
                Ok(Value::Array(
                    commands_ctx
                        .manifest
                        .commands
                        .iter()
                        .map(|command| json!({ "id": command.id, "title": command.title }))
                        .collect(),
                ))
            },
        )
        .async_fn(
            "notify",
            Signature::new()
                .param("title", "string")
                .param("body", "string")
                .returns("void"),
            move |args, responder| {
                let raw_title = match text_arg(&args, 0, "title") {
                    Ok(title) if !title.is_empty() && title.len() <= 200 => title,
                    _ => return responder.reject("title must be 1 to 200 bytes"),
                };
                let (title, body) = sanitize_toast(
                    &raw_title,
                    args.get(1).and_then(Value::as_str).unwrap_or_default(),
                );
                if title.is_empty() {
                    return responder.reject("title must hold visible text");
                }
                let heading = format!(
                    "{}: {title}",
                    crate::control_doorbell::prompt_text(&notify_ctx.manifest.name, 100)
                );
                notify_ctx.env.toast(&heading, &body);
                responder.resolve(Value::Null);
            },
        )
        .async_fn(
            "openSettings",
            Signature::new().returns("void"),
            move |_, responder| {
                if !settings_ctx.alive() {
                    return responder.reject(STOPPED);
                }
                settings_ctx.env.open_plugin_settings(&settings_ctx.id);
                responder.resolve(Value::Null);
            },
        )
        .event(COMMAND, "{ command: string }")
}

fn sanitize_toast(title: &str, body: &str) -> (String, String) {
    (
        crate::control_doorbell::prompt_text(title, 200),
        crate::control_doorbell::prompt_text(body, 1000),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_sanitizer_strips_control_and_bidi_characters() {
        let (title, body) =
            sanitize_toast("Alert\n\u{202e}spoof", "line1\r\nline2\u{200f}\u{0000}");
        assert_eq!(title, "Alertspoof");
        assert_eq!(body, "line1line2");
        let (_, long_body) = sanitize_toast("ok", &"a".repeat(5000));
        assert_eq!(long_body.chars().count(), 1000);
        assert!(long_body.ends_with('…'));
    }

    #[test]
    fn coordinator_v3_env_opens_plugin_settings_directly() {
        use super::super::super::env::{CoordinatorV3Env, V3Env};
        use crate::coordinator::ShellEffect;

        let world = crate::tab_lifecycle::tests::World::new(0);
        let _ = world.app.take_effects();
        let env = CoordinatorV3Env::new(Arc::downgrade(&world.app));
        env.open_plugin_settings("demo-plugin");
        assert_eq!(
            world.app.take_effects(),
            vec![ShellEffect::OpenSettings(Some(
                ardia_ui::settings::SettingsDestination::plugin("demo-plugin")
            ))]
        );
    }

    #[test]
    fn open_settings_scopes_to_calling_plugin_id() {
        use super::super::super::env::{DevtoolsOp, Done, Guard, V3Env, Watcher};
        use super::super::super::manager::{Manager, ManagerConfig};
        use super::super::super::ui::{UiOp, UiSink};
        use ardia_ui::plugins::disclosure::AccessToggle;
        use parking_lot::Mutex;

        struct RecordingEnv {
            opened: Mutex<Vec<String>>,
        }

        impl V3Env for RecordingEnv {
            fn state(&self) -> Option<Arc<ardia_state::BrowserState>> {
                None
            }

            fn watch(&self, _changed: Watcher) -> Option<Guard> {
                None
            }

            fn dispatch(
                &self,
                _action: ardia_state::Action,
            ) -> Result<Option<ardia_state::TabId>, String> {
                Ok(None)
            }

            fn control(&self, method: &str, _params: Value, done: Done) {
                done(Err(format!("{method} unavailable")));
            }

            fn devtools(&self, _op: DevtoolsOp, done: Done) {
                done(Err("devtools unavailable".into()));
            }

            fn changed(&self) {}

            fn toast(&self, _title: &str, _message: &str) {}

            fn open_plugin_settings(&self, plugin_id: &str) {
                self.opened.lock().push(plugin_id.to_owned());
            }
        }

        struct NoopUi;
        impl UiSink for NoopUi {
            fn send(&self, _op: UiOp) {}
        }

        let env = Arc::new(RecordingEnv {
            opened: Mutex::new(Vec::new()),
        });
        let data = tempfile::tempdir().unwrap();
        let config = tempfile::tempdir().unwrap();
        let manager = Manager::new(
            ManagerConfig {
                data_dir: data.path().to_path_buf(),
                config_dir: config.path().to_path_buf(),
                isolated: true,
                persist_grants: false,
            },
            Arc::clone(&env) as Arc<dyn V3Env>,
            Arc::new(NoopUi),
        );
        let dir = config.path().join("plugins").join("self-settings");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            json!({
                "manifest": 3,
                "id": "self-settings",
                "name": "Self Settings",
                "version": "1.0.0",
                "main": "src/main.ts",
                "capabilities": { "chrome": true }
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("src/main.ts"),
            r#"import { openSettings } from "ardia/chrome";
(openSettings as unknown as (id?: string) => Promise<void>)("other-plugin");
"#,
        )
        .unwrap();
        manager.discover();
        assert_eq!(
            manager.set_grant("self-settings", AccessToggle::Enabled, true),
            Ok(true)
        );
        manager.enable("self-settings").expect("plugin starts");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while env.opened.lock().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(*env.opened.lock(), vec!["self-settings".to_owned()]);
        manager.shutdown();
    }
}
