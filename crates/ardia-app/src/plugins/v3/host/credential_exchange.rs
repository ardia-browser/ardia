use std::sync::{Arc, Weak};

use ardia_shell::{HostModule, Signature};
use serde_json::{Value, json};

use super::{PluginCtx, STOPPED, text_arg};
use crate::credential_exchange::{self, CredentialExchangeStore, MAX_BYTES, MAX_ITEMS, StoreEvent};

pub const MODULE: &str = "ardia/credentialExchange";
pub const RECEIVED: &str = "received";
pub const FAILED: &str = "failed";

const DENIED: &str = "credential exchange requires the credentialExchange capability";

fn authorized(ctx: &PluginCtx) -> bool {
    ctx.alive() && ctx.effective.enabled && ctx.manifest.capabilities.credential_exchange
}

fn require_access(ctx: &PluginCtx) -> Result<(), String> {
    if !ctx.alive() {
        return Err(STOPPED.into());
    }
    if !ctx.effective.enabled || !ctx.manifest.capabilities.credential_exchange {
        return Err(DENIED.into());
    }
    Ok(())
}

fn watch_store(ctx: &Arc<PluginCtx>, store: &Arc<CredentialExchangeStore>) {
    if !authorized(ctx) {
        return;
    }
    let weak: Weak<PluginCtx> = Arc::downgrade(ctx);
    let guard = store.subscribe(move |event| {
        let Some(ctx) = weak.upgrade() else {
            return;
        };
        if !authorized(&ctx) {
            return;
        }
        match event {
            StoreEvent::Received(summary) => {
                if let Ok(payload) = serde_json::to_value(&summary) {
                    ctx.emit(MODULE, RECEIVED, &payload);
                }
            }
            StoreEvent::Failed(error) => {
                ctx.emit(MODULE, FAILED, &json!({ "error": error }));
            }
        }
    });
    ctx.teardown.on_close(Box::new(move || drop(guard)));
}

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    module_with_store(ctx, Arc::clone(credential_exchange::store()))
}

pub fn module_with_store(ctx: &Arc<PluginCtx>, store: Arc<CredentialExchangeStore>) -> HostModule {
    watch_store(ctx, &store);
    let status_ctx = Arc::clone(ctx);
    let pending_ctx = Arc::clone(ctx);
    let take_ctx = Arc::clone(ctx);
    let dismiss_ctx = Arc::clone(ctx);
    let pending_store = Arc::clone(&store);
    let take_store = Arc::clone(&store);
    let dismiss_store = store;

    HostModule::new(MODULE)
        .doc("Receives native OS credential exports such as Apple Passwords Credential Exchange.")
        .sync_fn(
            "status",
            Signature::new()
                .returns("{ supported: boolean; platform: string; maxItems: number; maxBytes: number }"),
            move |_| {
                require_access(&status_ctx)?;
                status_ctx.audit.record("credentialExchange", "status");
                Ok(json!({
                    "supported": credential_exchange::supported(),
                    "platform": credential_exchange::platform_name(),
                    "maxItems": MAX_ITEMS,
                    "maxBytes": MAX_BYTES,
                }))
            },
        )
        .sync_fn(
            "pending",
            Signature::new().returns(
                "Array<{ id: string; receivedAt: number; exporterName: string; exporterRelyingParty: string; formatVersion: string; accountCount: number; itemCount: number; totalItemsInExport: number; truncated: boolean; unsupportedCounts: Record<string, number> }>",
            ),
            move |_| {
                require_access(&pending_ctx)?;
                pending_ctx.audit.record("credentialExchange", "pending");
                let summaries = pending_store.pending();
                serde_json::to_value(summaries)
                    .map_err(|error| format!("failed to serialize pending summaries: {error}"))
            },
        )
        .sync_fn(
            "take",
            Signature::new()
                .param("id", "string")
                .returns("Record<string, unknown> | null"),
            move |args| {
                require_access(&take_ctx)?;
                let id = text_arg(&args, 0, "id")?;
                take_ctx
                    .audit
                    .record("credentialExchange", &format!("take {id}"));
                match take_store.take(&id) {
                    Some(batch) => serde_json::to_value(&batch)
                        .map_err(|error| format!("failed to serialize credential batch: {error}")),
                    None => Ok(Value::Null),
                }
            },
        )
        .sync_fn(
            "dismiss",
            Signature::new().param("id", "string").returns("boolean"),
            move |args| {
                require_access(&dismiss_ctx)?;
                let id = text_arg(&args, 0, "id")?;
                dismiss_ctx
                    .audit
                    .record("credentialExchange", &format!("dismiss {id}"));
                Ok(Value::Bool(dismiss_store.dismiss(&id)))
            },
        )
        .event(
            RECEIVED,
            "{ id: string; receivedAt: number; exporterName: string; exporterRelyingParty: string; formatVersion: string; accountCount: number; itemCount: number; totalItemsInExport: number; truncated: boolean; unsupportedCounts: Record<string, number> }",
        )
        .event(FAILED, "{ error: string }")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use ardia_shell::host_module::HostRegistry;
    use ardia_state::{Action, BrowserState, TabId};
    use parking_lot::RwLock;

    use super::*;
    use crate::credential_exchange::{
        ExportedAccount, ExportedCredential, ExportedItem, ExportedPayload,
    };
    use crate::plugins::v3::env::{DevtoolsOp, Done, Guard, V3Env, Watcher};
    use crate::plugins::v3::event_journal::EventJournal;
    use crate::plugins::v3::grants::Effective;
    use crate::plugins::v3::host::{CtxParts, ThemeInfo, cdp, storage};
    use crate::plugins::v3::manifest;
    use crate::plugins::v3::ui::{UiOp, UiSink};

    struct StubEnv;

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
        fn changed(&self) {}
        fn toast(&self, _title: &str, _message: &str) {}
    }

    struct StubSink;

    impl UiSink for StubSink {
        fn send(&self, _op: UiOp) {}
    }

    fn test_ctx(caps_json: &str, enabled: bool) -> Arc<PluginCtx> {
        let parsed = manifest::parse(&format!(
            r#"{{"manifest":3,"id":"vault-test","name":"Vault Test","main":"main.ts","capabilities":{caps_json}}}"#
        ))
        .unwrap();
        PluginCtx::new(CtxParts {
            id: parsed.id.clone(),
            dir: PathBuf::from("/tmp/vault-test"),
            storage_dir: PathBuf::from("/tmp/vault-test-storage"),
            config_dir: PathBuf::from("/tmp/vault-test-config"),
            manifest: parsed,
            effective: Effective {
                enabled,
                ..Effective::default()
            },
            isolated: true,
            env: Arc::new(StubEnv),
            ui: Arc::new(StubSink),
            theme: Arc::new(RwLock::new(ThemeInfo::default())),
            cdp_routes: Arc::new(cdp::Routes::default()),
            journal: Arc::new(EventJournal::in_memory()),
            profile_gate: Arc::new(storage::ProfileStoreGate::default()),
        })
    }

    fn call_sync(registry: &HostRegistry, name: &str, args: Value) -> Result<Value, String> {
        let raw = registry.call_sync(MODULE, name, &args.to_string());
        let decoded: Value = serde_json::from_str(&raw).unwrap();
        if let Some(error) = decoded.get("e").and_then(Value::as_str) {
            Err(error.to_owned())
        } else {
            Ok(decoded.get("v").cloned().unwrap_or(Value::Null))
        }
    }

    fn sample_payload() -> ExportedPayload {
        ExportedPayload {
            exporter_name: "Passwords".to_owned(),
            exporter_relying_party: "apple.com".to_owned(),
            format_version: "1.0".to_owned(),
            truncated: false,
            total_items_in_export: 1,
            unsupported_counts: BTreeMap::new(),
            accounts: vec![ExportedAccount {
                id: "acct-1".to_owned(),
                user_name: "alice".to_owned(),
                email: "alice@example.com".to_owned(),
                full_name: "Alice".to_owned(),
                items: vec![ExportedItem {
                    id: "item-1".to_owned(),
                    title: "Example".to_owned(),
                    subtitle: "alice".to_owned(),
                    favorite: false,
                    created_at: None,
                    updated_at: None,
                    urls: vec!["https://example.com".to_owned()],
                    tags: Vec::new(),
                    credentials: vec![ExportedCredential::BasicAuth {
                        username: "alice".to_owned(),
                        password: "top-secret-value".to_owned(),
                    }],
                }],
            }],
        }
    }

    #[test]
    fn plugins_without_credential_exchange_capability_are_rejected() {
        let store = CredentialExchangeStore::new();
        let summary = store.enqueue(sample_payload());

        for (caps, enabled) in [
            ("{}", true),
            (r#"{"fullAccess":true,"secrets":true}"#, true),
            (r#"{"credentialExchange":true}"#, false),
        ] {
            let ctx = test_ctx(caps, enabled);
            let registry =
                HostRegistry::new(vec![module_with_store(&ctx, Arc::clone(&store))]).unwrap();
            assert!(call_sync(&registry, "status", json!([])).is_err());
            assert!(call_sync(&registry, "pending", json!([])).is_err());
            assert!(call_sync(&registry, "take", json!([summary.id])).is_err());
            assert!(call_sync(&registry, "dismiss", json!([summary.id])).is_err());
        }
        assert_eq!(store.pending().len(), 1);
    }

    #[test]
    fn authorized_plugin_can_query_status_pending_take_and_dismiss() {
        let store = CredentialExchangeStore::new();
        let ctx = test_ctx(r#"{"credentialExchange":true}"#, true);
        let registry =
            HostRegistry::new(vec![module_with_store(&ctx, Arc::clone(&store))]).unwrap();

        let status = call_sync(&registry, "status", json!([])).unwrap();
        assert_eq!(status["maxItems"], json!(MAX_ITEMS));
        assert_eq!(status["maxBytes"], json!(MAX_BYTES));
        assert_eq!(
            status["platform"],
            json!(credential_exchange::platform_name())
        );

        let first = store.enqueue(sample_payload());
        let second = store.enqueue(sample_payload());

        let pending = call_sync(&registry, "pending", json!([])).unwrap();
        assert_eq!(pending.as_array().unwrap().len(), 2);
        assert!(!pending.to_string().contains("top-secret-value"));

        let taken = call_sync(&registry, "take", json!([first.id])).unwrap();
        assert_eq!(taken["id"], json!(first.id));
        assert_eq!(
            taken["accounts"][0]["items"][0]["credentials"][0]["password"],
            json!("top-secret-value")
        );
        assert_eq!(
            call_sync(&registry, "take", json!([first.id])).unwrap(),
            Value::Null
        );

        assert_eq!(
            call_sync(&registry, "dismiss", json!([second.id])).unwrap(),
            json!(true)
        );
        assert_eq!(
            call_sync(&registry, "dismiss", json!([second.id])).unwrap(),
            json!(false)
        );
        assert!(
            call_sync(&registry, "pending", json!([]))
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
