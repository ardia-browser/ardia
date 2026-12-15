use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroize;

pub const MAX_ITEMS: usize = 2000;
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PENDING_BATCHES: usize = 8;
pub const PENDING_TTL: Duration = Duration::from_secs(15 * 60);

fn default_totp_period() -> u16 {
    30
}

fn default_totp_digits() -> u16 {
    6
}

fn default_totp_algorithm() -> String {
    "SHA1".to_owned()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedCustomField {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub concealed: bool,
}

impl ExportedCustomField {
    fn zeroize_secrets(&mut self) {
        self.label.zeroize();
        self.value.zeroize();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ExportedCredential {
    #[serde(rename = "basic-auth")]
    BasicAuth {
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
    },
    #[serde(rename = "totp", rename_all = "camelCase")]
    Totp {
        #[serde(default)]
        uri: String,
        #[serde(default)]
        secret_base32: String,
        #[serde(default = "default_totp_period")]
        period: u16,
        #[serde(default = "default_totp_digits")]
        digits: u16,
        #[serde(default = "default_totp_algorithm")]
        algorithm: String,
        #[serde(default)]
        issuer: String,
        #[serde(default)]
        username: String,
    },
    #[serde(rename = "note")]
    Note {
        #[serde(default)]
        content: String,
    },
    #[serde(rename = "credit-card", rename_all = "camelCase")]
    CreditCard {
        #[serde(default)]
        number: String,
        #[serde(default)]
        holder_name: String,
        #[serde(default)]
        expiry_month: String,
        #[serde(default)]
        expiry_year: String,
        #[serde(default)]
        verification_number: String,
        #[serde(default)]
        brand: String,
    },
    #[serde(rename = "address")]
    Address {
        #[serde(default)]
        street: String,
        #[serde(default)]
        city: String,
        #[serde(default)]
        state: String,
        #[serde(default)]
        zip: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        phone: String,
        #[serde(default)]
        email: String,
    },
    #[serde(rename = "passkey", rename_all = "camelCase")]
    Passkey {
        #[serde(default)]
        credential_id: String,
        #[serde(default)]
        rp_id: String,
        #[serde(default)]
        user_name: String,
        #[serde(default)]
        user_display_name: String,
        #[serde(default)]
        user_handle: String,
        #[serde(default)]
        key_base64_url: String,
    },
    #[serde(rename = "custom-fields")]
    CustomFields {
        #[serde(default)]
        fields: Vec<ExportedCustomField>,
    },
}

impl ExportedCredential {
    fn zeroize_secrets(&mut self) {
        match self {
            ExportedCredential::BasicAuth { username, password } => {
                username.zeroize();
                password.zeroize();
            }
            ExportedCredential::Totp {
                uri,
                secret_base32,
                algorithm,
                issuer,
                username,
                ..
            } => {
                uri.zeroize();
                secret_base32.zeroize();
                algorithm.zeroize();
                issuer.zeroize();
                username.zeroize();
            }
            ExportedCredential::Note { content } => {
                content.zeroize();
            }
            ExportedCredential::CreditCard {
                number,
                holder_name,
                expiry_month,
                expiry_year,
                verification_number,
                brand,
            } => {
                number.zeroize();
                holder_name.zeroize();
                expiry_month.zeroize();
                expiry_year.zeroize();
                verification_number.zeroize();
                brand.zeroize();
            }
            ExportedCredential::Address {
                street,
                city,
                state,
                zip,
                country,
                phone,
                email,
            } => {
                street.zeroize();
                city.zeroize();
                state.zeroize();
                zip.zeroize();
                country.zeroize();
                phone.zeroize();
                email.zeroize();
            }
            ExportedCredential::Passkey {
                credential_id,
                rp_id,
                user_name,
                user_display_name,
                user_handle,
                key_base64_url,
            } => {
                credential_id.zeroize();
                rp_id.zeroize();
                user_name.zeroize();
                user_display_name.zeroize();
                user_handle.zeroize();
                key_base64_url.zeroize();
            }
            ExportedCredential::CustomFields { fields } => {
                for field in fields.iter_mut() {
                    field.zeroize_secrets();
                }
                fields.clear();
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub credentials: Vec<ExportedCredential>,
}

impl ExportedItem {
    fn zeroize_secrets(&mut self) {
        self.id.zeroize();
        self.title.zeroize();
        self.subtitle.zeroize();
        for url in &mut self.urls {
            url.zeroize();
        }
        self.urls.clear();
        for tag in &mut self.tags {
            tag.zeroize();
        }
        self.tags.clear();
        for credential in &mut self.credentials {
            credential.zeroize_secrets();
        }
        self.credentials.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub full_name: String,
    #[serde(default)]
    pub items: Vec<ExportedItem>,
}

impl ExportedAccount {
    fn zeroize_secrets(&mut self) {
        self.id.zeroize();
        self.user_name.zeroize();
        self.email.zeroize();
        self.full_name.zeroize();
        for item in &mut self.items {
            item.zeroize_secrets();
        }
        self.items.clear();
    }
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedPayload {
    #[serde(default)]
    pub exporter_name: String,
    #[serde(default)]
    pub exporter_relying_party: String,
    #[serde(default)]
    pub format_version: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub total_items_in_export: usize,
    #[serde(default)]
    pub unsupported_counts: BTreeMap<String, usize>,
    #[serde(default)]
    pub accounts: Vec<ExportedAccount>,
}

impl Drop for ExportedPayload {
    fn drop(&mut self) {
        for account in &mut self.accounts {
            account.zeroize_secrets();
        }
        self.accounts.clear();
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCredentialExchangeBatch {
    pub id: String,
    pub received_at: u64,
    pub exporter_name: String,
    pub exporter_relying_party: String,
    pub format_version: String,
    pub truncated: bool,
    pub total_items_in_export: usize,
    pub unsupported_counts: BTreeMap<String, usize>,
    pub accounts: Vec<ExportedAccount>,
}

impl Drop for NativeCredentialExchangeBatch {
    fn drop(&mut self) {
        for account in &mut self.accounts {
            account.zeroize_secrets();
        }
        self.accounts.clear();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCredentialImportSummary {
    pub id: String,
    pub received_at: u64,
    pub exporter_name: String,
    pub exporter_relying_party: String,
    pub format_version: String,
    pub account_count: usize,
    pub item_count: usize,
    pub total_items_in_export: usize,
    pub truncated: bool,
    pub unsupported_counts: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreEvent {
    Received(PendingCredentialImportSummary),
    Failed(String),
}

type Subscriber = Arc<dyn Fn(StoreEvent) + Send + Sync>;

struct StoredBatch {
    summary: PendingCredentialImportSummary,
    batch: NativeCredentialExchangeBatch,
    stored_at: Instant,
}

#[derive(Default)]
struct StoreState {
    batches: VecDeque<StoredBatch>,
    subscribers: Vec<(u64, Subscriber)>,
    next_sub_id: u64,
}

pub struct CredentialExchangeStore {
    state: Mutex<StoreState>,
}

pub struct SubscriptionGuard {
    store: Arc<CredentialExchangeStore>,
    id: u64,
}

impl Drop for SubscriptionGuard {
    fn drop(&mut self) {
        self.store
            .state
            .lock()
            .subscribers
            .retain(|(id, _)| *id != self.id);
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
}

pub fn valid_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 || bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    }) && Uuid::parse_str(token).is_ok()
}

pub fn parse_and_validate_export(raw_json: &str) -> Result<ExportedPayload, String> {
    if raw_json.len() > MAX_BYTES {
        return Err(format!(
            "Credential export exceeds the {MAX_BYTES}-byte limit"
        ));
    }
    let mut payload: ExportedPayload = serde_json::from_str(raw_json)
        .map_err(|error| format!("Invalid credential export payload: {error}"))?;
    let mut seen_items = 0usize;
    let mut kept_items = 0usize;
    for account in &mut payload.accounts {
        seen_items = seen_items.saturating_add(account.items.len());
        let remaining = MAX_ITEMS.saturating_sub(kept_items);
        if account.items.len() > remaining {
            for extra in &mut account.items[remaining..] {
                extra.zeroize_secrets();
            }
            account.items.truncate(remaining);
            payload.truncated = true;
        }
        kept_items = kept_items.saturating_add(account.items.len());
    }
    if payload.total_items_in_export < seen_items {
        payload.total_items_in_export = seen_items;
    }
    if payload.format_version.is_empty() {
        payload.format_version = "1.0".to_owned();
    }
    Ok(payload)
}

impl CredentialExchangeStore {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(StoreState::default()),
        })
    }

    pub fn subscribe(
        self: &Arc<Self>,
        callback: impl Fn(StoreEvent) + Send + Sync + 'static,
    ) -> SubscriptionGuard {
        let mut state = self.state.lock();
        state.next_sub_id = state.next_sub_id.wrapping_add(1).max(1);
        let id = state.next_sub_id;
        state.subscribers.push((id, Arc::new(callback)));
        SubscriptionGuard {
            store: Arc::clone(self),
            id,
        }
    }

    fn prune_expired(state: &mut StoreState, now: Instant) {
        state
            .batches
            .retain(|entry| now.saturating_duration_since(entry.stored_at) < PENDING_TTL);
    }

    fn broadcast(&self, event: StoreEvent) {
        let subscribers: Vec<Subscriber> = self
            .state
            .lock()
            .subscribers
            .iter()
            .map(|(_, sub)| Arc::clone(sub))
            .collect();
        for subscriber in subscribers {
            subscriber(event.clone());
        }
    }

    pub fn enqueue(&self, payload: ExportedPayload) -> PendingCredentialImportSummary {
        self.enqueue_at(payload, Instant::now())
    }

    pub fn enqueue_at(
        &self,
        mut payload: ExportedPayload,
        now: Instant,
    ) -> PendingCredentialImportSummary {
        let id = Uuid::new_v4().to_string();
        let received_at = now_epoch_ms();
        let accounts = std::mem::take(&mut payload.accounts);
        let account_count = accounts.len();
        let item_count: usize = accounts.iter().map(|account| account.items.len()).sum();
        let total_items_in_export = payload.total_items_in_export.max(item_count);
        let exporter_name = std::mem::take(&mut payload.exporter_name);
        let exporter_relying_party = std::mem::take(&mut payload.exporter_relying_party);
        let format_version = if payload.format_version.is_empty() {
            "1.0".to_owned()
        } else {
            std::mem::take(&mut payload.format_version)
        };
        let unsupported_counts = std::mem::take(&mut payload.unsupported_counts);
        let truncated = payload.truncated;

        let summary = PendingCredentialImportSummary {
            id: id.clone(),
            received_at,
            exporter_name: exporter_name.clone(),
            exporter_relying_party: exporter_relying_party.clone(),
            format_version: format_version.clone(),
            account_count,
            item_count,
            total_items_in_export,
            truncated,
            unsupported_counts: unsupported_counts.clone(),
        };
        let batch = NativeCredentialExchangeBatch {
            id,
            received_at,
            exporter_name,
            exporter_relying_party,
            format_version,
            truncated,
            total_items_in_export,
            unsupported_counts,
            accounts,
        };

        {
            let mut state = self.state.lock();
            Self::prune_expired(&mut state, now);
            while state.batches.len() >= MAX_PENDING_BATCHES {
                let _ = state.batches.pop_front();
            }
            state.batches.push_back(StoredBatch {
                summary: summary.clone(),
                batch,
                stored_at: now,
            });
        }
        self.broadcast(StoreEvent::Received(summary.clone()));
        summary
    }

    pub fn notify_failure(&self, error: String) {
        self.broadcast(StoreEvent::Failed(error));
    }

    pub fn pending(&self) -> Vec<PendingCredentialImportSummary> {
        self.pending_at(Instant::now())
    }

    pub fn pending_at(&self, now: Instant) -> Vec<PendingCredentialImportSummary> {
        let mut state = self.state.lock();
        Self::prune_expired(&mut state, now);
        state
            .batches
            .iter()
            .map(|entry| entry.summary.clone())
            .collect()
    }

    pub fn take(&self, id: &str) -> Option<NativeCredentialExchangeBatch> {
        self.take_at(id, Instant::now())
    }

    pub fn take_at(&self, id: &str, now: Instant) -> Option<NativeCredentialExchangeBatch> {
        let mut state = self.state.lock();
        Self::prune_expired(&mut state, now);
        let index = state
            .batches
            .iter()
            .position(|entry| entry.summary.id == id)?;
        state.batches.remove(index).map(|entry| entry.batch)
    }

    pub fn dismiss(&self, id: &str) -> bool {
        self.dismiss_at(id, Instant::now())
    }

    pub fn dismiss_at(&self, id: &str, now: Instant) -> bool {
        let mut state = self.state.lock();
        Self::prune_expired(&mut state, now);
        let Some(index) = state
            .batches
            .iter()
            .position(|entry| entry.summary.id == id)
        else {
            return false;
        };
        state.batches.remove(index).is_some()
    }
}

pub fn store() -> &'static Arc<CredentialExchangeStore> {
    static STORE: OnceLock<Arc<CredentialExchangeStore>> = OnceLock::new();
    STORE.get_or_init(CredentialExchangeStore::new)
}

pub fn supported() -> bool {
    native::supported()
}

pub fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

pub fn handle_import_token(token: String, on_error: impl FnOnce(String) + Send + 'static) {
    if !valid_token(&token) {
        let message = "Invalid credential exchange import token".to_owned();
        store().notify_failure(message.clone());
        on_error(message);
        return;
    }
    if !supported() {
        let message = "Importing from Apple Passwords requires macOS 26 or later".to_owned();
        store().notify_failure(message.clone());
        on_error(message);
        return;
    }
    let finish_error = Box::new(on_error);
    native::import_token(
        &token,
        Box::new(move |outcome| match outcome {
            Ok(mut raw_json) => {
                let parsed = parse_and_validate_export(&raw_json);
                raw_json.zeroize();
                match parsed {
                    Ok(payload) => {
                        store().enqueue(payload);
                    }
                    Err(message) => {
                        log::warn!("credential exchange import parse failed: {message}");
                        store().notify_failure(message.clone());
                        finish_error(message);
                    }
                }
            }
            Err(message) => {
                log::warn!("credential exchange import failed: {message}");
                store().notify_failure(message.clone());
                finish_error(message);
            }
        }),
    );
}

#[cfg(credential_exchange_shim)]
mod native {
    use std::ffi::{CStr, CString, c_char, c_void};

    type Done = Box<dyn FnOnce(Result<String, String>) + Send>;
    type ImportCallback = extern "C" fn(*mut c_void, *const c_char, *const c_char);

    unsafe extern "C" {
        fn ardia_credential_exchange_supported() -> bool;
        fn ardia_credential_exchange_import(
            token_ptr: *const c_char,
            ctx: *mut c_void,
            cb: ImportCallback,
        );
    }

    extern "C" fn import_completed(
        ctx: *mut c_void,
        json_ptr: *const c_char,
        err_ptr: *const c_char,
    ) {
        if ctx.is_null() {
            return;
        }
        let done = unsafe { Box::from_raw(ctx.cast::<Done>()) };
        let result = if !json_ptr.is_null() {
            Ok(unsafe { CStr::from_ptr(json_ptr) }
                .to_string_lossy()
                .into_owned())
        } else if !err_ptr.is_null() {
            Err(unsafe { CStr::from_ptr(err_ptr) }
                .to_string_lossy()
                .into_owned())
        } else {
            Err("Credential exchange import returned no data".to_owned())
        };
        done(result);
    }

    pub fn supported() -> bool {
        unsafe { ardia_credential_exchange_supported() }
    }

    pub fn import_token(token: &str, done: Done) {
        let Ok(c_token) = CString::new(token) else {
            done(Err("Invalid credential exchange import token".to_owned()));
            return;
        };
        let ctx = Box::into_raw(Box::new(done)).cast::<c_void>();
        unsafe { ardia_credential_exchange_import(c_token.as_ptr(), ctx, import_completed) };
    }
}

#[cfg(not(credential_exchange_shim))]
mod native {
    type Done = Box<dyn FnOnce(Result<String, String>) + Send>;

    pub fn supported() -> bool {
        false
    }

    pub fn import_token(_token: &str, done: Done) {
        done(Err(
            "Importing from Apple Passwords requires macOS 26 or later".to_owned(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_payload(password: &str, item_count: usize) -> ExportedPayload {
        let items = (0..item_count)
            .map(|idx| ExportedItem {
                id: format!("item-{idx}"),
                title: format!("Example {idx}"),
                subtitle: "alice@example.com".to_owned(),
                favorite: idx == 0,
                created_at: Some(1_700_000_000_000),
                updated_at: Some(1_700_000_000_000),
                urls: vec!["https://example.com".to_owned()],
                tags: vec!["work".to_owned()],
                credentials: vec![
                    ExportedCredential::BasicAuth {
                        username: "alice".to_owned(),
                        password: password.to_owned(),
                    },
                    ExportedCredential::Totp {
                        uri: "otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP&algorithm=SHA1&digits=6&period=30&issuer=Example".to_owned(),
                        secret_base32: "JBSWY3DPEHPK3PXP".to_owned(),
                        period: 30,
                        digits: 6,
                        algorithm: "SHA1".to_owned(),
                        issuer: "Example".to_owned(),
                        username: "alice".to_owned(),
                    },
                ],
            })
            .collect();
        ExportedPayload {
            exporter_name: "Passwords".to_owned(),
            exporter_relying_party: "apple.com".to_owned(),
            format_version: "1.0".to_owned(),
            truncated: false,
            total_items_in_export: item_count,
            unsupported_counts: BTreeMap::from([("sshKey".to_owned(), 1)]),
            accounts: vec![ExportedAccount {
                id: "acct-1".to_owned(),
                user_name: "alice".to_owned(),
                email: "alice@example.com".to_owned(),
                full_name: "Alice Example".to_owned(),
                items,
            }],
        }
    }

    #[test]
    fn valid_token_accepts_canonical_uuids_and_rejects_malformed_inputs() {
        assert!(valid_token("550E8400-E29B-41D4-A716-446655440000"));
        assert!(valid_token("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!valid_token(""));
        assert!(!valid_token("not-a-uuid"));
        assert!(!valid_token("550e8400e29b41d4a716446655440000"));
        assert!(!valid_token("550e8400-e29b-41d4-a716-44665544000g"));
        assert!(!valid_token(&"a".repeat(65)));
    }

    #[test]
    fn parse_and_validate_enforces_byte_and_item_caps() {
        let oversized = " ".repeat(MAX_BYTES + 1);
        assert!(parse_and_validate_export(&oversized).is_err());

        let too_many = sample_payload("hunter2", MAX_ITEMS + 25);
        let raw = serde_json::to_string(&too_many).unwrap();
        let parsed = parse_and_validate_export(&raw).unwrap();
        assert!(parsed.truncated);
        assert_eq!(parsed.total_items_in_export, MAX_ITEMS + 25);
        assert_eq!(parsed.accounts[0].items.len(), MAX_ITEMS);
    }

    #[test]
    fn enqueue_pending_take_dismiss_never_leaks_secrets_in_summaries() {
        let store = CredentialExchangeStore::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let _guard = store.subscribe(move |event| {
            seen_clone.lock().push(event);
        });

        let secret = "super-secret-password-9999";
        let summary = store.enqueue(sample_payload(secret, 2));
        let summary_json = serde_json::to_string(&summary).unwrap();
        assert!(!summary_json.contains(secret));
        assert!(!summary_json.contains("JBSWY3DPEHPK3PXP"));
        assert!(!summary_json.contains("alice@example.com"));
        assert_eq!(summary.item_count, 2);
        assert_eq!(summary.account_count, 1);

        let pending = store.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0], summary);
        let pending_json = serde_json::to_string(&pending).unwrap();
        assert!(!pending_json.contains(secret));

        let taken = store.take(&summary.id).unwrap();
        assert_eq!(taken.id, summary.id);
        assert_eq!(taken.accounts[0].items.len(), 2);
        let taken_json = serde_json::to_value(&taken).unwrap();
        assert_eq!(
            taken_json["accounts"][0]["items"][0]["credentials"][0],
            json!({ "type": "basic-auth", "username": "alice", "password": secret })
        );
        assert!(store.take(&summary.id).is_none());
        assert!(store.pending().is_empty());

        let second = store.enqueue(sample_payload("other-secret", 1));
        assert!(store.dismiss(&second.id));
        assert!(!store.dismiss(&second.id));
        assert!(store.pending().is_empty());

        assert_eq!(seen.lock().len(), 2);
    }

    #[test]
    fn queue_cap_evicts_oldest_and_ttl_expires_untouched_batches() {
        let store = CredentialExchangeStore::new();
        let start = Instant::now();
        let mut ids = Vec::new();
        for idx in 0..(MAX_PENDING_BATCHES + 3) {
            let summary = store.enqueue_at(sample_payload(&format!("pw-{idx}"), 1), start);
            ids.push(summary.id);
        }
        let pending = store.pending_at(start);
        assert_eq!(pending.len(), MAX_PENDING_BATCHES);
        assert!(store.take_at(&ids[0], start).is_none());
        assert!(store.take_at(&ids[1], start).is_none());
        assert!(store.take_at(&ids[2], start).is_none());
        assert!(store.take_at(&ids[3], start).is_some());

        let expired_time = start + PENDING_TTL + Duration::from_secs(1);
        assert!(store.pending_at(expired_time).is_empty());
        assert!(store.take_at(&ids[4], expired_time).is_none());
    }
}
