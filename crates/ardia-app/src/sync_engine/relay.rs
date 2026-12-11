use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ardia_state::sync_engine::scope::TransportError;
use ardia_state::sync_engine::sync_core::SyncKeys;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ed25519_dalek::{Signer, SigningKey};
use parking_lot::Mutex;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use url::Url;
use zeroize::Zeroizing;

use super::keys::KeyStore;

pub const RELAY_MAX_BLOB_BYTES: usize = 8 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const DEVICE_KEY_PREFIX: &str = "relay-ed25519-";

static HTTP: LazyLock<Option<(tokio::runtime::Runtime, reqwest::Client)>> = LazyLock::new(|| {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .ok()?;
    let client = reqwest::Client::builder()
        .redirect_policy(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    Some((runtime, client))
});

pub struct PullResult {
    pub fetched: Vec<(String, Vec<u8>)>,
    pub present: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    #[error("Sync relay is unreachable. Check your connection and try again.")]
    Unavailable,
    #[error("This device was removed from sync.")]
    Unauthorized,
    #[error("This sync chain was not found on the relay.")]
    ChainMissing,
    #[error("Sync relay storage quota was reached.")]
    QuotaExceeded,
    #[error("Sync relay is rate limiting requests.")]
    RateLimited(u64),
    #[error("Sync relay returned an invalid response.")]
    Invalid,
    #[error("Sync sequence reused on relay.")]
    SeqReused {
        highest_seq: u64,
        highest_hash: Option<String>,
    },
    #[error("Sync relay requires snapshot catch-up.")]
    CatchUpRequired {
        floor_seq: u64,
        snapshot_id: Option<String>,
        cutoff_hlc: Option<String>,
    },
    #[error("Sync relay log epoch changed.")]
    EpochChanged { log_epoch: i64 },
    #[error("Sync relay conflict: {0}")]
    Conflict(String),
}

impl From<RelayError> for TransportError {
    fn from(value: RelayError) -> Self {
        match value {
            RelayError::ChainMissing => TransportError::ChainMissing,
            other => TransportError::Unreadable(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScopeHead {
    pub head_seq: i64,
    pub floor_seq: i64,
    pub snapshot_id: Option<String>,
    pub snapshot_seq: i64,
    pub cutoff_hlc: Option<String>,
    pub device_highest_seq: i64,
    pub device_highest_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HelloReply {
    pub relay_url: String,
    pub server_time_ms: i64,
    pub log_epoch: i64,
    pub key_epoch: i64,
    pub quota_bytes: i64,
    pub used_bytes: i64,
    pub retention_days: u64,
    pub wrapped_cdk: Option<String>,
    #[serde(default)]
    pub scopes: BTreeMap<String, ScopeHead>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PulledOp {
    pub server_seq: i64,
    pub file_id: String,
    pub device_id: String,
    pub client_seq: i64,
    pub sha256: String,
    pub size_bytes: i64,
    pub key_epoch: i64,
    pub created_at_ms: i64,
    pub inline_b64: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PullReply {
    pub log_epoch: i64,
    pub head_seq: i64,
    pub floor_seq: i64,
    pub snapshot_id: Option<String>,
    pub snapshot_seq: i64,
    pub cutoff_hlc: Option<String>,
    pub server_time_ms: i64,
    pub has_more: bool,
    pub ops: Vec<PulledOp>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PushReply {
    pub already_have: bool,
    pub server_seq: i64,
    pub file_id: String,
    pub server_time_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairOpenReply {
    pub slot_id: String,
    pub code: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairJoinReply {
    pub slot_id: String,
    pub opener_payload: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairPollReply {
    pub status: String,
    pub chain_tag: Option<String>,
    pub confirm_bundle: Option<String>,
    pub joiner_device_name: Option<String>,
    pub joiner_ed25519_pub: Option<String>,
    pub joiner_payload: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Hello {
        relay_url: String,
        server_time_ms: i64,
        log_epoch: i64,
        key_epoch: i64,
        session_id: String,
    },
    Op {
        scope_tag: String,
        server_seq: i64,
        file_id: String,
        device_id: String,
        client_seq: i64,
        sha256: String,
        size_bytes: i64,
        key_epoch: i64,
        inline_b64: Option<String>,
    },
    Compacted {
        scope_tag: String,
        floor_seq: i64,
        snapshot_id: String,
    },
    KeyRotated {
        key_epoch: i64,
    },
    Revoked,
    Goaway {
        jitter_ms: u64,
    },
    Pong {
        server_time_ms: i64,
    },
}

struct CursorState {
    log_epoch: Option<i64>,
    key_epoch: i64,
    scope_cursors: HashMap<String, i64>,
    client_seqs: HashMap<String, i64>,
    inline_cache: HashMap<(String, String), Vec<u8>>,
    relay_url: String,
}

pub struct Relay {
    chain_tag: String,
    device_id: String,
    signing_key: SigningKey,
    state: Mutex<CursorState>,
    ws_connected: AtomicBool,
}

impl Relay {
    pub fn load_or_create_device_key(
        key_store: &dyn KeyStore,
        device_id: &str,
    ) -> Result<SigningKey, RelayError> {
        let account = format!("{DEVICE_KEY_PREFIX}{device_id}");
        if let Some(saved) = key_store.load(&account)
            && saved.len() == 32
        {
            let mut seed = [0u8; 32];
            seed.copy_from_slice(&saved);
            return Ok(SigningKey::from_bytes(&seed));
        }
        let seed = Zeroizing::new(random_seed()?);
        if !key_store.save(&seed[..], &account) {
            return Err(RelayError::Unavailable);
        }
        Ok(SigningKey::from_bytes(&seed))
    }

    pub fn delete_device_key(key_store: &dyn KeyStore, device_id: &str) {
        key_store.delete(&format!("{DEVICE_KEY_PREFIX}{device_id}"));
    }

    pub fn new(
        base_url: String,
        chain_tag: String,
        device_id: String,
        signing_key: SigningKey,
    ) -> Self {
        Relay {
            chain_tag,
            device_id,
            signing_key,
            state: Mutex::new(CursorState {
                log_epoch: None,
                key_epoch: 1,
                scope_cursors: HashMap::new(),
                client_seqs: HashMap::new(),
                inline_cache: HashMap::new(),
                relay_url: base_url.trim_end_matches('/').to_owned(),
            }),
            ws_connected: AtomicBool::new(false),
        }
    }

    pub fn ws_connected(&self) -> bool {
        self.ws_connected.load(Ordering::Acquire)
    }

    pub fn public_key_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.signing_key.verifying_key().to_bytes())
    }

    pub fn base_url(&self) -> String {
        self.state.lock().relay_url.clone()
    }

    pub fn chain_tag(&self) -> &str {
        &self.chain_tag
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn bootstrap(&self, recovery_entropy: &[u8]) -> Result<(), RelayError> {
        let recovery_seed = SyncKeys::derive_recovery_seed(recovery_entropy);
        let recovery_key = SigningKey::from_bytes(&recovery_seed);
        let recovery_pub = URL_SAFE_NO_PAD.encode(recovery_key.verifying_key().to_bytes());
        let body = serde_json::to_vec(&json!({
            "device_id": self.device_id,
            "ed25519_pub": self.public_key_b64(),
            "recovery_pub": recovery_pub,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let path = format!("/v1/chains/{}/bootstrap", self.chain_tag);
        let resp = self.signed_request(Method::POST, &path, "", body, &[], None)?;
        if resp.status.is_success() {
            Ok(())
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn recover_with_entropy(&self, recovery_entropy: &[u8]) -> Result<(), RelayError> {
        let recovery_seed = SyncKeys::derive_recovery_seed(recovery_entropy);
        let recovery_key = SigningKey::from_bytes(&recovery_seed);
        let body = serde_json::to_vec(&json!({
            "device_id": self.device_id,
            "ed25519_pub": self.public_key_b64(),
        }))
        .map_err(|_| RelayError::Invalid)?;
        let path = format!("/v1/chains/{}/recover", self.chain_tag);
        let resp = self.signed_request(Method::POST, &path, "", body, &[], Some(&recovery_key))?;
        if resp.status.is_success() {
            Ok(())
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn probe_health(base_url: &str) -> bool {
        let Some((runtime, client)) = HTTP.as_ref() else {
            return false;
        };
        let url = format!("{}/healthz", base_url.trim_end_matches('/'));
        runtime.block_on(async {
            client
                .get(url)
                .timeout(Duration::from_secs(4))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
        })
    }

    pub fn hello(&self) -> Result<HelloReply, RelayError> {
        let path = format!("/v1/chains/{}/hello", self.chain_tag);
        let resp = self.signed_request(Method::GET, &path, "", Vec::new(), &[], None)?;
        if !resp.status.is_success() {
            return Err(classify_error(resp.status, &resp.body, &resp.retry_after));
        }
        let reply: HelloReply =
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)?;
        let mut st = self.state.lock();
        if let Some(prev) = st.log_epoch
            && prev != reply.log_epoch
        {
            st.scope_cursors.clear();
        }
        st.log_epoch = Some(reply.log_epoch);
        st.key_epoch = reply.key_epoch;
        if !reply.relay_url.is_empty()
            && ardia_ui::sync_api::relay_url(&format!("ardia-relay:{}", reply.relay_url)).is_some()
        {
            st.relay_url = reply.relay_url.trim_end_matches('/').to_owned();
        }
        for (scope_tag, head) in &reply.scopes {
            let entry = st.client_seqs.entry(scope_tag.clone()).or_insert(0);
            if head.device_highest_seq > *entry {
                *entry = head.device_highest_seq;
            }
        }
        Ok(reply)
    }

    pub fn push_sealed(
        &self,
        scope_tag: &str,
        file_id: &str,
        sealed: &[u8],
    ) -> Result<PushReply, RelayError> {
        let (client_seq, key_epoch, cursor) = {
            let mut st = self.state.lock();
            let next = {
                let seq = st.client_seqs.entry(scope_tag.to_owned()).or_insert(0);
                *seq += 1;
                *seq
            };
            let cursor = st.scope_cursors.get(scope_tag).copied();
            (next, st.key_epoch, cursor)
        };
        let sha = sha256_hex(sealed);
        let path = format!("/v1/chains/{}/scopes/{scope_tag}/ops", self.chain_tag);
        let seq_str = client_seq.to_string();
        let epoch_str = key_epoch.to_string();
        let cursor_str = cursor.map(|c| c.to_string());
        let mut extra = vec![
            ("x-ardia-file-id", file_id),
            ("x-ardia-client-seq", seq_str.as_str()),
            ("x-ardia-key-epoch", epoch_str.as_str()),
            ("x-ardia-sha256", sha.as_str()),
        ];
        if let Some(c) = cursor_str.as_deref() {
            extra.push(("x-ardia-cursor-seq", c));
        }
        let resp = self.signed_request(Method::POST, &path, "", sealed.to_vec(), &extra, None)?;
        if resp.status.is_success() {
            let reply: PushReply =
                serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)?;
            let mut st = self.state.lock();
            let cur = st.scope_cursors.entry(scope_tag.to_owned()).or_insert(0);
            if reply.server_seq > *cur {
                *cur = reply.server_seq;
            }
            return Ok(reply);
        }
        let err = classify_error(resp.status, &resp.body, &resp.retry_after);
        if let RelayError::SeqReused { highest_seq, .. } = &err {
            let mut st = self.state.lock();
            st.client_seqs
                .insert(scope_tag.to_owned(), *highest_seq as i64);
        }
        Err(err)
    }

    pub fn pull_scope(
        &self,
        scope_tag: &str,
        known_ids: &std::collections::HashSet<String>,
    ) -> Result<PullResult, RelayError> {
        let mut since = 0i64;
        let mut epoch = self.state.lock().log_epoch;
        let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
        let mut present: Vec<String> = Vec::new();
        let path = format!("/v1/chains/{}/scopes/{scope_tag}/ops", self.chain_tag);

        loop {
            let query = match epoch {
                Some(ep) => format!("since={since}&epoch={ep}&limit=200"),
                None => format!("since={since}&limit=200"),
            };
            let resp = self.signed_request(Method::GET, &path, &query, Vec::new(), &[], None)?;
            if !resp.status.is_success() {
                let err = classify_error(resp.status, &resp.body, &resp.retry_after);
                match err {
                    RelayError::EpochChanged { log_epoch } => {
                        self.state.lock().log_epoch = Some(log_epoch);
                        self.state.lock().scope_cursors.remove(scope_tag);
                        epoch = Some(log_epoch);
                        since = 0;
                        fetched.clear();
                        present.clear();
                        continue;
                    }
                    RelayError::CatchUpRequired {
                        snapshot_id: Some(snap_id),
                        floor_seq,
                        ..
                    } => {
                        if !known_ids.contains(&snap_id) {
                            let bytes = self.get_blob(scope_tag, &snap_id)?;
                            fetched.push((snap_id.clone(), bytes));
                        }
                        present.push(snap_id);
                        since = floor_seq as i64;
                        continue;
                    }
                    other => return Err(other),
                }
            }
            let reply: PullReply =
                serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)?;
            self.state.lock().log_epoch = Some(reply.log_epoch);
            if let Some(snap_id) = reply.snapshot_id.as_ref() {
                present.push(snap_id.clone());
                if !known_ids.contains(snap_id)
                    && !fetched.iter().any(|(id, _)| id == snap_id)
                    && let Ok(bytes) = self.get_blob(scope_tag, snap_id)
                {
                    fetched.push((snap_id.clone(), bytes));
                }
            }
            for op in &reply.ops {
                present.push(op.file_id.clone());
                since = since.max(op.server_seq);
                if known_ids.contains(&op.file_id) {
                    continue;
                }
                let cached = self
                    .state
                    .lock()
                    .inline_cache
                    .remove(&(scope_tag.to_owned(), op.file_id.clone()));
                let bytes = if let Some(b) = cached {
                    b
                } else if let Some(b64) = &op.inline_b64 {
                    STANDARD.decode(b64).map_err(|_| RelayError::Invalid)?
                } else {
                    self.get_blob(scope_tag, &op.file_id)?
                };
                fetched.push((op.file_id.clone(), bytes));
            }
            self.state
                .lock()
                .scope_cursors
                .insert(scope_tag.to_owned(), reply.head_seq.max(since));
            if !reply.has_more {
                break;
            }
        }
        Ok(PullResult { fetched, present })
    }

    pub fn get_blob(&self, scope_tag: &str, file_id: &str) -> Result<Vec<u8>, RelayError> {
        let path = format!(
            "/v1/chains/{}/scopes/{scope_tag}/blobs/{file_id}",
            self.chain_tag
        );
        let resp = self.signed_request(Method::GET, &path, "", Vec::new(), &[], None)?;
        if resp.status.is_success() {
            Ok(resp.body)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn remove_files(&self, scope_tag: &str, ids: &[String]) -> Result<(), RelayError> {
        if ids.is_empty() {
            return Ok(());
        }
        let path = format!("/v1/chains/{}/scopes/{scope_tag}/ops", self.chain_tag);
        let body =
            serde_json::to_vec(&json!({ "file_ids": ids })).map_err(|_| RelayError::Invalid)?;
        let resp = self.signed_request(Method::DELETE, &path, "", body, &[], None)?;
        if resp.status.is_success() {
            Ok(())
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn revoke_device(&self, target_device_id: &str) -> Result<Vec<String>, RelayError> {
        let path = format!("/v1/chains/{}/devices/{target_device_id}", self.chain_tag);
        let resp = self.signed_request(Method::DELETE, &path, "", Vec::new(), &[], None)?;
        if !resp.status.is_success() {
            return Err(classify_error(resp.status, &resp.body, &resp.retry_after));
        }
        let val: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
        let children = val
            .get("enrolled_children")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Ok(children)
    }

    pub fn generate_device_key_seed() -> Result<Zeroizing<[u8; 32]>, RelayError> {
        Ok(Zeroizing::new(random_seed()?))
    }

    pub fn device_key_pub_b64(seed: &[u8; 32]) -> String {
        let key = SigningKey::from_bytes(seed);
        URL_SAFE_NO_PAD.encode(key.verifying_key().to_bytes())
    }

    pub fn save_device_key_seed(
        key_store: &dyn KeyStore,
        device_id: &str,
        seed: &[u8; 32],
    ) -> bool {
        let account = format!("{DEVICE_KEY_PREFIX}{device_id}");
        key_store.save(seed, &account)
    }

    pub fn join_pairing_anonymous(
        base_url: &str,
        code: &str,
        device_name: &str,
        ed25519_pub: &str,
        joiner_payload: &str,
    ) -> Result<PairJoinReply, RelayError> {
        let (runtime, client) = HTTP.as_ref().ok_or(RelayError::Unavailable)?;
        let url = format!("{}/v1/pair/join", base_url.trim_end_matches('/'));
        let body = serde_json::to_vec(&json!({
            "code": code,
            "device_name": device_name,
            "ed25519_pub": ed25519_pub,
            "joiner_payload": joiner_payload,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = runtime.block_on(async move {
            let answer = client
                .post(url)
                .timeout(REQUEST_TIMEOUT)
                .header("content-type", "application/json")
                .body(body)
                .send()
                .await
                .map_err(|_| RelayError::Unavailable)?;
            let status = answer.status();
            let retry_after = answer
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let bytes = answer
                .bytes()
                .await
                .map_err(|_| RelayError::Unavailable)?
                .to_vec();
            Ok::<RawResponse, RelayError>(RawResponse {
                status,
                body: bytes,
                retry_after,
            })
        })?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn poll_pairing_anonymous(
        base_url: &str,
        slot_id: &str,
        consume: bool,
    ) -> Result<PairPollReply, RelayError> {
        let (runtime, client) = HTTP.as_ref().ok_or(RelayError::Unavailable)?;
        let suffix = if consume { "?consume=true" } else { "" };
        let url = format!(
            "{}/v1/pair/{slot_id}/poll{suffix}",
            base_url.trim_end_matches('/')
        );
        let resp = runtime.block_on(async move {
            let answer = client
                .get(url)
                .timeout(REQUEST_TIMEOUT)
                .send()
                .await
                .map_err(|_| RelayError::Unavailable)?;
            let status = answer.status();
            let retry_after = answer
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let bytes = answer
                .bytes()
                .await
                .map_err(|_| RelayError::Unavailable)?
                .to_vec();
            Ok::<RawResponse, RelayError>(RawResponse {
                status,
                body: bytes,
                retry_after,
            })
        })?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn open_pairing(&self, opener_payload: &str) -> Result<PairOpenReply, RelayError> {
        let body = serde_json::to_vec(&json!({
            "chain_tag": self.chain_tag,
            "opener_payload": opener_payload,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = self.signed_request(Method::POST, "/v1/pair/open", "", body, &[], None)?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn confirm_pairing(
        &self,
        slot_id: &str,
        new_device_id: &str,
        confirm_bundle: &str,
        wrapped_cdk: Option<&str>,
    ) -> Result<(), RelayError> {
        let path = format!("/v1/pair/{slot_id}/confirm");
        let body = serde_json::to_vec(&json!({
            "chain_tag": self.chain_tag,
            "new_device_id": new_device_id,
            "confirm_bundle": confirm_bundle,
            "wrapped_cdk": wrapped_cdk,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = self.signed_request(Method::POST, &path, "", body, &[], None)?;
        if resp.status.is_success() {
            Ok(())
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn spawn_stream(self: &Arc<Self>, on_wake: Arc<dyn Fn() + Send + Sync>) -> StreamGuard {
        let stop = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(tokio::sync::Notify::new());
        let Some((runtime, _)) = HTTP.as_ref() else {
            return StreamGuard { stop, notify };
        };
        let stop_bg = Arc::clone(&stop);
        let notify_bg = Arc::clone(&notify);
        let relay = Arc::clone(self);
        runtime.spawn(async move {
            let mut backoff_ms = 500u64;
            while !stop_bg.load(Ordering::Acquire) {
                let relay_step = Arc::clone(&relay);
                let stop_step = Arc::clone(&stop_bg);
                let wake_step = Arc::clone(&on_wake);
                let session_step = uuid::Uuid::new_v4().to_string();
                let outcome = tokio::task::spawn_blocking(move || {
                    run_ws_session(&relay_step, &stop_step, &wake_step, &session_step)
                })
                .await;
                match outcome {
                    Ok(WsOutcome::Revoked) => return,
                    Ok(WsOutcome::Goaway(jitter_ms)) => {
                        backoff_ms = 500;
                        wait_or_stop(
                            &notify_bg,
                            &stop_bg,
                            Duration::from_millis(jitter_ms.min(5_000)),
                        )
                        .await;
                    }
                    Ok(WsOutcome::ClosedAfterConnect) => {
                        backoff_ms = 500;
                        wait_or_stop(&notify_bg, &stop_bg, Duration::from_millis(250)).await;
                    }
                    Ok(WsOutcome::ConnectFailed) | Err(_) => {
                        wait_or_stop(&notify_bg, &stop_bg, Duration::from_millis(backoff_ms)).await;
                        backoff_ms = (backoff_ms * 2).min(15_000);
                    }
                }
            }
        });
        StreamGuard { stop, notify }
    }

    fn sign(
        &self,
        method: &str,
        path: &str,
        ts: i64,
        body: &[u8],
        override_key: Option<&SigningKey>,
    ) -> String {
        let key = override_key.unwrap_or(&self.signing_key);
        let msg = format!("{method}\n{path}\n{ts}\n{}", sha256_hex(body));
        URL_SAFE_NO_PAD.encode(key.sign(msg.as_bytes()).to_bytes())
    }

    fn signed_request(
        &self,
        method: Method,
        path: &str,
        query: &str,
        body: Vec<u8>,
        extra: &[(&str, &str)],
        override_key: Option<&SigningKey>,
    ) -> Result<RawResponse, RelayError> {
        let (runtime, client) = HTTP.as_ref().ok_or(RelayError::Unavailable)?;
        let base = self.base_url();
        let full = if query.is_empty() {
            format!("{base}{path}")
        } else {
            format!("{base}{path}?{query}")
        };
        let url = Url::parse(&full).map_err(|_| RelayError::Invalid)?;
        let ts = now_ms();
        let sig = self.sign(method.as_str(), path, ts, &body, override_key);
        let device_id = self.device_id.clone();
        let extra_owned: Vec<(String, String)> = extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();

        runtime.block_on(async move {
            let mut req = client
                .request(method, url)
                .timeout(REQUEST_TIMEOUT)
                .header("x-ardia-device", device_id)
                .header("x-ardia-timestamp", ts.to_string())
                .header("x-ardia-signature", sig);
            for (k, v) in extra_owned {
                req = req.header(k, v);
            }
            if !body.is_empty() {
                req = req.body(body);
            }
            let resp = req.send().await.map_err(|_| RelayError::Unavailable)?;
            let status = resp.status();
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let mut out = Vec::new();
            let mut answer = resp;
            let cap = if status.is_success() {
                RELAY_MAX_BLOB_BYTES + 256 * 1024
            } else {
                64 * 1024
            };
            while let Some(chunk) = answer.chunk().await.map_err(|_| RelayError::Unavailable)? {
                if out.len() + chunk.len() > cap {
                    return Err(RelayError::Invalid);
                }
                out.extend_from_slice(&chunk);
            }
            Ok(RawResponse {
                status,
                body: out,
                retry_after,
            })
        })
    }
}

pub struct StreamGuard {
    stop: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

enum WsOutcome {
    Revoked,
    Goaway(u64),
    ClosedAfterConnect,
    ConnectFailed,
}

async fn wait_or_stop(notify: &tokio::sync::Notify, stop: &AtomicBool, duration: Duration) {
    let mut notified = std::pin::pin!(notify.notified());
    notified.as_mut().enable();
    if stop.load(Ordering::Acquire) {
        return;
    }
    let _ = tokio::time::timeout(duration, notified).await;
}

struct ConnectedGuard<'a>(&'a AtomicBool);

impl Drop for ConnectedGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn run_ws_session(
    relay: &Relay,
    stop: &AtomicBool,
    on_wake: &Arc<dyn Fn() + Send + Sync>,
    session_id: &str,
) -> WsOutcome {
    let base = relay.base_url();
    let path = format!("/v1/chains/{}/stream", relay.chain_tag);
    let query = format!("session_id={session_id}&replace=true");
    let Ok(mut ws) = connect_ws(relay, &base, &path, &query) else {
        return WsOutcome::ConnectFailed;
    };
    relay.ws_connected.store(true, Ordering::Release);
    let _connected = ConnectedGuard(&relay.ws_connected);
    let mut last_ping = Instant::now();
    while !stop.load(Ordering::Acquire) {
        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(event) = serde_json::from_str::<StreamEvent>(text.as_str()) {
                    match event {
                        StreamEvent::Op {
                            scope_tag,
                            file_id,
                            inline_b64,
                            ..
                        } => {
                            if let Some(b64) = inline_b64
                                && let Ok(bytes) = STANDARD.decode(&b64)
                            {
                                let mut st = relay.state.lock();
                                if st.inline_cache.len() < 128 {
                                    st.inline_cache.insert((scope_tag, file_id), bytes);
                                }
                            }
                            on_wake();
                        }
                        StreamEvent::Compacted { .. } | StreamEvent::KeyRotated { .. } => {
                            on_wake();
                        }
                        StreamEvent::Revoked => {
                            on_wake();
                            let _ = ws.close(None);
                            return WsOutcome::Revoked;
                        }
                        StreamEvent::Goaway { jitter_ms } => {
                            let _ = ws.close(None);
                            return WsOutcome::Goaway(jitter_ms);
                        }
                        StreamEvent::Hello { .. } | StreamEvent::Pong { .. } => {}
                    }
                }
            }
            Ok(Message::Ping(p)) => {
                let _ = ws.send(Message::Pong(p));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref err))
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last_ping.elapsed() >= Duration::from_secs(25) {
                    last_ping = Instant::now();
                    if ws
                        .send(Message::Text("{\"type\":\"ping\"}".into()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let _ = ws.close(None);
    WsOutcome::ClosedAfterConnect
}

struct RawResponse {
    status: StatusCode,
    body: Vec<u8>,
    retry_after: Option<u64>,
}

enum WsStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.read(buf),
            WsStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.write(buf),
            WsStream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WsStream::Plain(s) => s.flush(),
            WsStream::Tls(s) => s.flush(),
        }
    }
}

fn connect_ws(
    relay: &Relay,
    base_url: &str,
    path: &str,
    query: &str,
) -> Result<tungstenite::WebSocket<WsStream>, RelayError> {
    let ws_base = if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return Err(RelayError::Invalid);
    };
    let full = format!("{ws_base}{path}?{query}");
    let url = Url::parse(&full).map_err(|_| RelayError::Invalid)?;
    let host = url.host_str().ok_or(RelayError::Invalid)?.to_owned();
    let port = url.port_or_known_default().ok_or(RelayError::Invalid)?;
    let tcp = TcpStream::connect((host.as_str(), port)).map_err(|_| RelayError::Unavailable)?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));

    let stream = if url.scheme() == "wss" {
        let mut root_store = rustls::RootCertStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = root_store.add(cert);
        }
        let cfg = rustls::ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth();
        let server_name =
            rustls::pki_types::ServerName::try_from(host).map_err(|_| RelayError::Invalid)?;
        let conn = rustls::ClientConnection::new(Arc::new(cfg), server_name)
            .map_err(|_| RelayError::Unavailable)?;
        WsStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
    } else {
        WsStream::Plain(tcp)
    };

    let ts = now_ms();
    let sig = relay.sign("GET", path, ts, &[], None);
    let mut req = full
        .into_client_request()
        .map_err(|_| RelayError::Invalid)?;
    req.headers_mut().insert(
        "x-ardia-device",
        HeaderValue::from_str(&relay.device_id).map_err(|_| RelayError::Invalid)?,
    );
    req.headers_mut().insert(
        "x-ardia-timestamp",
        HeaderValue::from_str(&ts.to_string()).map_err(|_| RelayError::Invalid)?,
    );
    req.headers_mut().insert(
        "x-ardia-signature",
        HeaderValue::from_str(&sig).map_err(|_| RelayError::Invalid)?,
    );
    let (ws, _) = tungstenite::client(req, stream).map_err(|_| RelayError::Unavailable)?;
    Ok(ws)
}

fn classify_error(status: StatusCode, body: &[u8], retry_after: &Option<u64>) -> RelayError {
    let val: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let code = val.get("error").and_then(Value::as_str).unwrap_or("");
    match (status, code) {
        (StatusCode::UNAUTHORIZED, _) => RelayError::Unauthorized,
        (StatusCode::NOT_FOUND, "chain_not_found") => RelayError::ChainMissing,
        (StatusCode::PAYLOAD_TOO_LARGE, _) => RelayError::QuotaExceeded,
        (StatusCode::TOO_MANY_REQUESTS, _) => RelayError::RateLimited(retry_after.unwrap_or(5)),
        (StatusCode::CONFLICT, "seq_reused") => RelayError::SeqReused {
            highest_seq: val.get("highest_seq").and_then(Value::as_u64).unwrap_or(0),
            highest_hash: val
                .get("highest_hash")
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        (StatusCode::CONFLICT, "catch_up_required") => RelayError::CatchUpRequired {
            floor_seq: val.get("floor_seq").and_then(Value::as_u64).unwrap_or(0),
            snapshot_id: val
                .get("snapshot_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            cutoff_hlc: val
                .get("cutoff_hlc")
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        (StatusCode::CONFLICT, "epoch_changed") => RelayError::EpochChanged {
            log_epoch: val.get("log_epoch").and_then(Value::as_i64).unwrap_or(1),
        },
        (StatusCode::CONFLICT, _) => RelayError::Conflict(code.to_owned()),
        _ => RelayError::Unavailable,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn random_seed() -> Result<[u8; 32], RelayError> {
    use ardia_crypto::Crypto as _;
    let mut bytes = [0u8; 32];
    ardia_crypto::Backend::fill_random(&mut bytes).map_err(|_| RelayError::Unavailable)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_ws_connected_starts_false_and_wait_or_stop_exits_promptly() {
        let relay = Relay::new(
            "https://sync.ardia.dev".to_owned(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            "dev-test".to_owned(),
            SigningKey::from_bytes(&[7u8; 32]),
        );
        assert!(!relay.ws_connected());
        let (runtime, _) = HTTP.as_ref().expect("relay runtime");
        let notify = Arc::new(tokio::sync::Notify::new());
        let stop = Arc::new(AtomicBool::new(true));
        let started = Instant::now();
        runtime.block_on(wait_or_stop(&notify, &stop, Duration::from_secs(10)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
