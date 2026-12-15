use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ardia_crypto::{Crypto, RustCrypto};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, HttpRequestExt as _, Method, RedirectPolicy, Request};
use jiff::Timestamp;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::folders::{
    BOOTSTRAP_TEXT, ComingSoonEntry, PinEntry, bundled_coming_soon, bundled_pin, compare_versions,
    parse_coming_soon, parse_pin,
};

pub const DEFAULT_MARKETPLACE_BASE: &str = "https://ardia.dev/api/plugins/v1";
pub const CATALOG_SIGNATURE_HEADER: &str = "x-ardia-catalog-signature";
pub const CATALOG_DOMAIN_SEPARATOR: &[u8] = b"ardia-marketplace-v1\0";
pub const OFFICIAL_TIER: &str = "official";
const MARKETPLACE_URL_ENV: &str = "ARDIA_MARKETPLACE_URL";
const MARKETPLACE_URL_KEY: &str = "marketplaceUrl";
const MARKETPLACE_DIR: &str = "marketplace";
const OFFICIAL_CACHE: &str = "official-catalog.signed";
const STATE_FILE: &str = "state.json";
const MAX_CATALOG_BYTES: usize = 4 * 1024 * 1024;
const MAX_SIGNATURE_BYTES: u64 = 4096;
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedKey {
    pub key_id: String,
    pub public_key: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEnvelope {
    pub tier: String,
    pub seq: u64,
    pub key_id: String,
    pub expires_at: Timestamp,
    pub revoked: Revocations,
    pub payload_json: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Revocations {
    pub yanked: BTreeSet<String>,
    pub killed: BTreeSet<String>,
}

impl Revocations {
    pub fn add(&mut self, sha: String, severity: Option<&str>) {
        if severity == Some("yank") {
            if !self.killed.contains(&sha) {
                self.yanked.insert(sha);
            }
        } else {
            self.yanked.remove(&sha);
            self.killed.insert(sha);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarketplaceState {
    pub official_seq: u64,
    pub official_digest: Option<String>,
    pub official_key_id: Option<String>,
    pub retired_official_keys: BTreeSet<String>,
    pub community_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialCatalog {
    pub pins: Vec<PinEntry>,
    pub coming_soon: Vec<ComingSoonEntry>,
}

pub fn marketplace_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(MARKETPLACE_DIR)
}

pub fn official_cache_path(data_dir: &Path) -> PathBuf {
    marketplace_dir(data_dir).join(OFFICIAL_CACHE)
}

pub fn state_path(data_dir: &Path) -> PathBuf {
    marketplace_dir(data_dir).join(STATE_FILE)
}

pub fn read_state(data_dir: &Path) -> MarketplaceState {
    let Ok(text) = std::fs::read_to_string(state_path(data_dir)) else {
        return MarketplaceState::default();
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        return MarketplaceState::default();
    };
    MarketplaceState {
        official_seq: doc.get("officialSeq").and_then(Value::as_u64).unwrap_or(0),
        official_digest: doc
            .get("officialDigest")
            .and_then(Value::as_str)
            .map(str::to_owned),
        official_key_id: doc
            .get("officialKeyId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        retired_official_keys: doc
            .get("retiredOfficialKeys")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        community_seq: doc.get("communitySeq").and_then(Value::as_u64).unwrap_or(0),
    }
}

pub fn write_state(data_dir: &Path, state: &MarketplaceState) -> std::io::Result<()> {
    let dir = marketplace_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(".state.json.tmp");
    let retired: Vec<&str> = state
        .retired_official_keys
        .iter()
        .map(String::as_str)
        .collect();
    let body = json!({
        "officialSeq": state.official_seq,
        "officialDigest": state.official_digest,
        "officialKeyId": state.official_key_id,
        "retiredOfficialKeys": retired,
        "communitySeq": state.community_seq,
    })
    .to_string();
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, state_path(data_dir))
}

fn decode_hex_key(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn parse_key_ring(bootstrap: &str) -> Vec<TrustedKey> {
    let Ok(doc) = serde_json::from_str::<Value>(bootstrap) else {
        return Vec::new();
    };
    doc.get("officialKeys")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|key| {
            let key_id = key
                .get("keyId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty() && id.len() <= 128)?;
            let public_key = decode_hex_key(key.get("publicKeyHex")?.as_str()?)?;
            Some(TrustedKey {
                key_id: key_id.to_owned(),
                public_key,
            })
        })
        .collect()
}

pub fn official_key_ring() -> &'static [TrustedKey] {
    static RING: LazyLock<Vec<TrustedKey>> = LazyLock::new(|| parse_key_ring(BOOTSTRAP_TEXT));
    &RING
}

pub fn verify_catalog_signature(
    payload: &[u8],
    signature_b64: &str,
    key_id: &str,
    ring: &[TrustedKey],
) -> Result<(), String> {
    if ring.is_empty() {
        return Err(
            "no official catalog key is configured, so network catalogs are refused".into(),
        );
    }
    let key = ring
        .iter()
        .find(|key| key.key_id == key_id)
        .ok_or_else(|| format!("catalog key {key_id} isn't in the trusted key ring"))?;
    let sig_bytes = BASE64
        .decode(signature_b64.trim())
        .map_err(|_| "invalid base64 catalog signature".to_owned())?;
    let signature: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "catalog signature must be 64 bytes".to_owned())?;
    let mut message = Vec::with_capacity(CATALOG_DOMAIN_SEPARATOR.len() + payload.len());
    message.extend_from_slice(CATALOG_DOMAIN_SEPARATOR);
    message.extend_from_slice(payload);
    if RustCrypto::ed25519_verify(&key.public_key, &message, &signature) {
        Ok(())
    } else {
        Err("catalog Ed25519 signature verification failed".into())
    }
}

fn is_sha(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn parse_catalog_envelope(text: &str, expected_tier: &str) -> Result<CatalogEnvelope, String> {
    if text.len() > MAX_CATALOG_BYTES {
        return Err("marketplace catalog exceeds 4 MB limit".into());
    }
    let doc: Value =
        serde_json::from_str(text).map_err(|e| format!("catalog JSON is invalid: {e}"))?;
    let schema_version = doc.get("schemaVersion").and_then(Value::as_u64);
    if schema_version != Some(1) {
        return Err(format!(
            "unsupported catalog schema version {schema_version:?}"
        ));
    }
    let tier = doc
        .get("tier")
        .and_then(Value::as_str)
        .ok_or_else(|| "catalog has no tier".to_owned())?;
    if tier != expected_tier {
        return Err(format!(
            "catalog tier {tier} does not match {expected_tier}"
        ));
    }
    let seq = doc
        .get("seq")
        .and_then(Value::as_u64)
        .filter(|seq| *seq > 0)
        .ok_or_else(|| "catalog has no positive seq".to_owned())?;
    let key_id = doc
        .get("keyId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "catalog has no keyId".to_owned())?
        .to_owned();
    let expires_at = doc
        .get("expiresAt")
        .and_then(Value::as_str)
        .ok_or_else(|| "catalog has no expiresAt".to_owned())?
        .parse::<Timestamp>()
        .map_err(|e| format!("catalog expiresAt is invalid: {e}"))?;
    let mut revoked = Revocations::default();
    match doc.get("revoked") {
        None => {}
        Some(Value::Array(list)) => {
            for entry in list {
                let sha = entry
                    .get("sha256")
                    .and_then(Value::as_str)
                    .filter(|sha| is_sha(sha))
                    .ok_or_else(|| "catalog revoked entry has no valid sha256".to_owned())?;
                revoked.add(
                    sha.to_owned(),
                    entry.get("severity").and_then(Value::as_str),
                );
            }
        }
        Some(_) => return Err("catalog revoked must be a list".into()),
    }
    Ok(CatalogEnvelope {
        tier: tier.to_owned(),
        seq,
        key_id,
        expires_at,
        revoked,
        payload_json: text.to_owned(),
    })
}

fn payload_digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn check_rollback(
    envelope: &CatalogEnvelope,
    state: &MarketplaceState,
    ring: &[TrustedKey],
) -> Result<(), String> {
    if state.retired_official_keys.contains(&envelope.key_id) {
        return Err(format!(
            "catalog rollback rejected: key {} was retired",
            envelope.key_id
        ));
    }
    if let Some(seen) = state.official_key_id.as_deref()
        && seen != envelope.key_id
    {
        let seen_pos = ring.iter().position(|key| key.key_id == seen);
        let next_pos = ring.iter().position(|key| key.key_id == envelope.key_id);
        if let (Some(seen_idx), Some(next_idx)) = (seen_pos, next_pos)
            && next_idx < seen_idx
        {
            return Err(format!(
                "catalog rollback rejected: key {} is older than {}",
                envelope.key_id, seen
            ));
        }
        return Ok(());
    }
    if envelope.seq < state.official_seq {
        return Err(format!(
            "catalog rollback rejected: seq {} is older than {}",
            envelope.seq, state.official_seq
        ));
    }
    if envelope.seq == state.official_seq
        && state.official_digest.as_deref() != Some(payload_digest(&envelope.payload_json).as_str())
    {
        return Err(format!(
            "catalog rollback rejected: seq {} was already seen with a different payload",
            envelope.seq
        ));
    }
    Ok(())
}

pub fn apply_revocations(mut pins: Vec<PinEntry>, revoked: &Revocations) -> Vec<PinEntry> {
    pins.retain(|entry| !revoked.killed.contains(&entry.sha256));
    for entry in &mut pins {
        entry.trusted.retain(|sha| !revoked.killed.contains(sha));
        if revoked.yanked.contains(&entry.sha256) {
            entry.url = None;
            entry.file = None;
        }
    }
    pins
}

fn offered(entry: &PinEntry) -> bool {
    entry.url.is_some() && entry.file.is_some()
}

fn bundled_wins(bundled: &PinEntry, network: &PinEntry) -> bool {
    offered(bundled)
        .cmp(&offered(network))
        .then_with(|| compare_versions(&bundled.version, &network.version))
        != std::cmp::Ordering::Less
}

pub fn merge_pins(
    bundled: Vec<PinEntry>,
    network: Vec<PinEntry>,
    revoked: &Revocations,
) -> Vec<PinEntry> {
    let mut merged = apply_revocations(network, revoked);
    for local in apply_revocations(bundled, revoked) {
        let Some(entry) = merged.iter_mut().find(|entry| entry.name == local.name) else {
            merged.push(local);
            continue;
        };
        let (mut winner, loser) = if bundled_wins(&local, entry) {
            (local, entry.clone())
        } else {
            (entry.clone(), local)
        };
        for sha in std::iter::once(loser.sha256).chain(loser.trusted) {
            if sha != winner.sha256 && !winner.trusted.contains(&sha) {
                winner.trusted.push(sha);
            }
        }
        *entry = winner;
    }
    merged
}

fn official_of(envelope: &CatalogEnvelope) -> OfficialCatalog {
    OfficialCatalog {
        pins: merge_pins(
            bundled_pin(),
            parse_pin(&envelope.payload_json),
            &envelope.revoked,
        ),
        coming_soon: parse_coming_soon(&envelope.payload_json),
    }
}

fn verified_envelope(
    text: &str,
    signature_b64: &str,
    ring: &[TrustedKey],
) -> Result<CatalogEnvelope, String> {
    let envelope = parse_catalog_envelope(text, OFFICIAL_TIER)?;
    verify_catalog_signature(text.as_bytes(), signature_b64, &envelope.key_id, ring)?;
    Ok(envelope)
}

fn publish(dir: &Path, name: &str, body: &[u8]) -> Result<(), String> {
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, body).map_err(|e| format!("failed to write {name}: {e}"))?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| format!("failed to publish {name}: {e}"))
}

pub fn ingest_official_catalog(
    data_dir: &Path,
    text: &str,
    signature_b64: Option<&str>,
    ring: &[TrustedKey],
    now: Timestamp,
) -> Result<OfficialCatalog, String> {
    if ring.is_empty() {
        return Err(
            "no official catalog key is configured, so network catalogs are refused".into(),
        );
    }
    let signature = signature_b64.ok_or_else(|| "missing catalog Ed25519 signature".to_owned())?;
    let envelope = verified_envelope(text, signature, ring)?;
    if envelope.expires_at <= now {
        return Err(format!("catalog expired at {}", envelope.expires_at));
    }
    let mut state = read_state(data_dir);
    check_rollback(&envelope, &state, ring)?;
    let dir = marketplace_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create marketplace dir: {e}"))?;
    let sealed = format!("{}\n{}", signature.trim(), envelope.payload_json);
    publish(&dir, OFFICIAL_CACHE, sealed.as_bytes())?;
    if let Some(previous) = state.official_key_id.as_ref()
        && previous != &envelope.key_id
    {
        state.retired_official_keys.insert(previous.clone());
    }
    state.official_seq = envelope.seq;
    state.official_digest = Some(payload_digest(&envelope.payload_json));
    state.official_key_id = Some(envelope.key_id.clone());
    write_state(data_dir, &state).map_err(|e| format!("failed to save marketplace state: {e}"))?;
    Ok(official_of(&envelope))
}

fn read_capped(path: &Path, limit: u64) -> Option<String> {
    super::folders::read_regular_capped(path, limit).ok()
}

fn cached_envelope(
    data_dir: &Path,
    ring: &[TrustedKey],
    now: Timestamp,
) -> Result<CatalogEnvelope, String> {
    let sealed = read_capped(
        &official_cache_path(data_dir),
        MAX_CATALOG_BYTES as u64 + MAX_SIGNATURE_BYTES + 1,
    )
    .ok_or_else(|| "no readable cached catalog".to_owned())?;
    let (signature, text) = sealed
        .split_once('\n')
        .ok_or_else(|| "the cached catalog has no signature line".to_owned())?;
    if signature.len() as u64 > MAX_SIGNATURE_BYTES {
        return Err("the cached catalog signature is too long".into());
    }
    let envelope = verified_envelope(text, signature, ring)?;
    if envelope.expires_at <= now {
        return Err(format!("catalog expired at {}", envelope.expires_at));
    }
    check_rollback(&envelope, &read_state(data_dir), ring)?;
    Ok(envelope)
}

pub fn load_cached_official(
    data_dir: &Path,
    ring: &[TrustedKey],
    now: Timestamp,
) -> Option<OfficialCatalog> {
    if ring.is_empty() || !official_cache_path(data_dir).exists() {
        return None;
    }
    match cached_envelope(data_dir, ring, now) {
        Ok(envelope) => Some(official_of(&envelope)),
        Err(problem) => {
            log::warn!(target: "ardia_app::plugins::marketplace", "cached official catalog refused: {problem}");
            None
        }
    }
}

pub fn bundled_official() -> OfficialCatalog {
    OfficialCatalog {
        pins: bundled_pin(),
        coming_soon: bundled_coming_soon().to_vec(),
    }
}

pub fn official_catalog_with(
    data_dir: &Path,
    ring: &[TrustedKey],
    now: Timestamp,
) -> OfficialCatalog {
    load_cached_official(data_dir, ring, now).unwrap_or_else(bundled_official)
}

pub fn official_catalog_for(data_dir: &Path) -> OfficialCatalog {
    official_catalog_with(data_dir, official_key_ring(), Timestamp::now())
}

pub fn configured_official_url() -> String {
    if let Ok(explicit) = std::env::var(MARKETPLACE_URL_ENV)
        && !explicit.trim().is_empty()
    {
        return explicit.trim().to_owned();
    }
    if let Ok(instance) = std::env::var("ARDIA_INSTANCE")
        && let Some(base) = instance.split(',').find_map(|piece| {
            let (k, v) = piece.split_once('=')?;
            (k.trim() == MARKETPLACE_URL_KEY && !v.trim().is_empty()).then(|| v.trim())
        })
    {
        return format!("{}/official/catalog.json", base.trim_end_matches('/'));
    }
    format!("{DEFAULT_MARKETPLACE_BASE}/official/catalog.json")
}

fn is_allowed_catalog_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    match parsed.scheme() {
        "https" => parsed.host_str().is_some_and(|h| !h.is_empty()),
        "http" => matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")),
        _ => false,
    }
}

pub fn fetch_official_catalog_from(
    data_dir: &Path,
    url: &str,
    ring: &[TrustedKey],
    now: Timestamp,
) -> Result<OfficialCatalog, String> {
    if ring.is_empty() {
        return Err(
            "no official catalog key is configured, so network catalogs are refused".into(),
        );
    }
    if !is_allowed_catalog_url(url) {
        return Err(format!("disallowed marketplace catalog URL: {url}"));
    }
    let client = reqwest_client::ReqwestClient::user_agent("Ardia")
        .map_err(|e| format!("failed to build marketplace HTTP client: {e}"))?;
    let request = Request::builder()
        .method(Method::GET)
        .uri(url)
        .timeout(FETCH_TIMEOUT)
        .follow_redirects(RedirectPolicy::FollowLimit(3))
        .body(AsyncBody::empty())
        .map_err(|e| format!("failed to build marketplace request: {e}"))?;
    let (status, signature, body) = futures::executor::block_on(async {
        let mut response = client
            .send(request)
            .await
            .map_err(|e| format!("marketplace catalog request failed: {e}"))?;
        let status = response.status();
        let signature = response
            .headers()
            .get(CATALOG_SIGNATURE_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let mut bytes = Vec::new();
        response
            .body_mut()
            .take((MAX_CATALOG_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .await
            .map_err(|e| format!("failed to read marketplace catalog body: {e}"))?;
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err("marketplace catalog exceeds 4 MB limit".to_owned());
        }
        let body = String::from_utf8(bytes)
            .map_err(|_| "marketplace catalog body is not valid UTF-8".to_owned())?;
        Ok::<_, String>((status, signature, body))
    })?;
    if !status.is_success() {
        return Err(format!(
            "marketplace catalog returned HTTP {}",
            status.as_u16()
        ));
    }
    ingest_official_catalog(data_dir, &body, signature.as_deref(), ring, now)
}

pub fn fetch_official_catalog(data_dir: &Path) -> Result<OfficialCatalog, String> {
    fetch_official_catalog_from(
        data_dir,
        &configured_official_url(),
        official_key_ring(),
        Timestamp::now(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use ed25519_dalek::{Signer, SigningKey};

    use super::*;

    const FIXTURE: &str = include_str!("testdata/catalog-signature.json");
    const NOW: &str = "2026-12-13T00:00:00Z";

    struct Fixture {
        ring: Vec<TrustedKey>,
        payload: String,
        signature: String,
    }

    fn node_fixture() -> Fixture {
        let doc: Value = serde_json::from_str(FIXTURE).unwrap();
        let ring = parse_key_ring(
            &json!({"officialKeys": [{"keyId": doc["keyId"], "publicKeyHex": doc["publicKeyHex"]}]})
                .to_string(),
        );
        assert_eq!(ring.len(), 1);
        Fixture {
            ring,
            payload: doc["payload"].as_str().unwrap().to_owned(),
            signature: doc["signature"].as_str().unwrap().to_owned(),
        }
    }

    fn now() -> Timestamp {
        NOW.parse().unwrap()
    }

    struct Signer25519 {
        key: SigningKey,
        ring: Vec<TrustedKey>,
    }

    impl Signer25519 {
        fn new(seed: u8, key_id: &str) -> Self {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let ring = vec![TrustedKey {
                key_id: key_id.to_owned(),
                public_key: key.verifying_key().to_bytes(),
            }];
            Signer25519 { key, ring }
        }

        fn sign(&self, payload: &str) -> String {
            let mut message = CATALOG_DOMAIN_SEPARATOR.to_vec();
            message.extend_from_slice(payload.as_bytes());
            BASE64.encode(self.key.sign(&message).to_bytes())
        }
    }

    fn catalog(seq: u64, expires_at: &str, version: &str) -> String {
        let platform = super::super::folders::PLATFORM_ARTIFACT;
        let mut artifacts = serde_json::Map::new();
        artifacts.insert(
            platform.to_owned(),
            json!({
                "file": format!("cli-plugin-{version}-{platform}.tar.gz"),
                "url": format!("https://downloads.ardia.example/cli-plugin-{version}.tar.gz"),
                "sha256": "a".repeat(64)
            }),
        );
        json!({
            "version": 1,
            "schemaVersion": 1,
            "tier": "official",
            "keyId": "official-test",
            "seq": seq,
            "expiresAt": expires_at,
            "plugins": [{
                "manifest": 3,
                "name": "cli",
                "title": "Command Line",
                "blurb": "Drive Ardia from your terminal.",
                "icon": "terminal.fill",
                "version": version,
                "artifacts": artifacts,
                "reservedPrograms": ["ardia"]
            }],
            "comingSoon": [{
                "name": "ai",
                "title": "AI",
                "blurb": "Chat with your tabs.",
                "icon": "sparkles",
                "experiment": "officialPluginsAi"
            }],
            "revoked": []
        })
        .to_string()
    }

    #[test]
    fn a_node_signed_catalog_verifies_byte_for_byte_in_rust() {
        let fixture = node_fixture();
        verify_catalog_signature(
            fixture.payload.as_bytes(),
            &fixture.signature,
            "fixture-throwaway",
            &fixture.ring,
        )
        .unwrap();
        let tampered = fixture.payload.replacen("0.9.1", "0.9.2", 1);
        assert!(
            verify_catalog_signature(
                tampered.as_bytes(),
                &fixture.signature,
                "fixture-throwaway",
                &fixture.ring
            )
            .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let official = ingest_official_catalog(
            dir.path(),
            &fixture.payload,
            Some(&fixture.signature),
            &fixture.ring,
            now(),
        )
        .unwrap();
        let cli = official.pins.iter().find(|e| e.name == "cli").unwrap();
        assert!(cli.trusts(&"1".repeat(64)));
        assert!(
            cli.trusts(&"2".repeat(64)),
            "a yanked SHA stays trusted for the copies already installed"
        );
        assert_ne!(cli.sha256, "2".repeat(64));
        assert_eq!(official.coming_soon.len(), 1);
    }

    #[test]
    fn an_empty_key_ring_refuses_every_network_catalog_and_keeps_the_bundled_pin() {
        let fixture = node_fixture();
        let dir = tempfile::tempdir().unwrap();
        let err = ingest_official_catalog(
            dir.path(),
            &fixture.payload,
            Some(&fixture.signature),
            &[],
            now(),
        )
        .unwrap_err();
        assert!(err.contains("no official catalog key"), "{err}");
        let err = fetch_official_catalog_from(
            dir.path(),
            "http://127.0.0.1:9/official/catalog.json",
            &[],
            now(),
        )
        .unwrap_err();
        assert!(err.contains("no official catalog key"), "{err}");
        assert!(!official_cache_path(dir.path()).exists());
        assert_eq!(
            official_catalog_with(dir.path(), &[], now()),
            bundled_official()
        );
    }

    #[test]
    fn a_bootstrap_key_ring_keeps_only_well_formed_keys() {
        let good = "ab".repeat(32);
        let bootstrap = json!({
            "officialKeys": [
                {"keyId": "official-2026", "publicKeyHex": good},
                {"keyId": "official-2027", "publicKeyHex": "CD".repeat(32)},
                {"keyId": "", "publicKeyHex": good},
                {"keyId": "short", "publicKeyHex": "ab".repeat(31)},
                {"keyId": "not-hex", "publicKeyHex": "zz".repeat(32)},
                {"publicKeyHex": good}
            ],
            "catalog": {"version": 1, "plugins": []}
        })
        .to_string();
        let ring = parse_key_ring(&bootstrap);
        let ids: Vec<&str> = ring.iter().map(|key| key.key_id.as_str()).collect();
        assert_eq!(ids, ["official-2026", "official-2027"]);
        assert_eq!(ring[0].public_key, [0xab; 32]);
        assert_eq!(ring[1].public_key, [0xcd; 32]);
        assert!(parse_key_ring("not json").is_empty());
        let doc: Value = serde_json::from_str(BOOTSTRAP_TEXT).unwrap();
        assert_eq!(
            official_key_ring().len(),
            doc["officialKeys"].as_array().unwrap().len()
        );
    }

    #[test]
    fn a_catalog_needs_its_tier_seq_key_and_a_future_expiry() {
        let signer = Signer25519::new(7, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let ingest = |text: &str| {
            ingest_official_catalog(
                dir.path(),
                text,
                Some(&signer.sign(text)),
                &signer.ring,
                now(),
            )
        };
        let good = catalog(3, "2027-01-01T00:00:00Z", "0.9.1");
        let strip = |field: &str| {
            let mut doc: Value = serde_json::from_str(&good).unwrap();
            doc.as_object_mut().unwrap().remove(field);
            doc.to_string()
        };
        assert!(ingest(&strip("tier")).unwrap_err().contains("tier"));
        assert!(ingest(&strip("seq")).unwrap_err().contains("seq"));
        assert!(
            ingest(&strip("expiresAt"))
                .unwrap_err()
                .contains("expiresAt")
        );
        assert!(
            ingest(&strip("schemaVersion"))
                .unwrap_err()
                .contains("schema")
        );
        let community = good.replace("\"tier\":\"official\"", "\"tier\":\"community\"");
        assert!(ingest(&community).unwrap_err().contains("tier"));
        let expired = catalog(3, "2026-12-12T23:59:59Z", "0.9.1");
        assert!(ingest(&expired).unwrap_err().contains("expired"));
        let other_key = good.replace("official-test", "someone-else");
        assert!(ingest(&other_key).unwrap_err().contains("key ring"));
        assert!(
            ingest_official_catalog(dir.path(), &good, None, &signer.ring, now())
                .unwrap_err()
                .contains("missing")
        );
        ingest(&good).unwrap();
        assert_eq!(read_state(dir.path()).official_seq, 3);
    }

    #[test]
    fn rollback_and_same_seq_replays_with_new_bytes_are_refused() {
        let signer = Signer25519::new(9, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let ingest = |text: &str| {
            ingest_official_catalog(
                dir.path(),
                text,
                Some(&signer.sign(text)),
                &signer.ring,
                now(),
            )
        };
        ingest(&catalog(3, "2027-01-01T00:00:00Z", "0.9.1")).unwrap();
        ingest(&catalog(3, "2027-01-01T00:00:00Z", "0.9.1")).unwrap();
        let err = ingest(&catalog(3, "2027-01-01T00:00:00Z", "0.9.2")).unwrap_err();
        assert!(err.contains("already seen"), "{err}");
        let err = ingest(&catalog(2, "2027-01-01T00:00:00Z", "0.9.0")).unwrap_err();
        assert!(err.contains("rollback"), "{err}");
        let newer = ingest(&catalog(4, "2027-01-01T00:00:00Z", "0.9.3")).unwrap();
        assert_eq!(newer.pins[0].version, "0.9.3");
    }

    fn seal(dir: &Path, signature: &str, text: &str) {
        std::fs::write(official_cache_path(dir), format!("{signature}\n{text}")).unwrap();
    }

    #[test]
    fn the_cached_catalog_is_reverified_on_every_load() {
        let signer = Signer25519::new(11, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let text = catalog(5, "2027-01-01T00:00:00Z", "0.9.4");
        let ingested = ingest_official_catalog(
            dir.path(),
            &text,
            Some(&signer.sign(&text)),
            &signer.ring,
            now(),
        )
        .unwrap();
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            ingested
        );

        let tampered = text.replace("0.9.4", "6.6.6");
        seal(dir.path(), &signer.sign(&text), &tampered);
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            bundled_official(),
            "a payload that isn't the one its signature covers is refused"
        );

        let mut state = read_state(dir.path());
        seal(dir.path(), &signer.sign(&tampered), &tampered);
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            bundled_official(),
            "a re-signed cache that isn't the payload this seq was accepted with is refused"
        );

        let older = catalog(4, "2027-01-01T00:00:00Z", "0.9.3");
        seal(dir.path(), &signer.sign(&older), &older);
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            bundled_official()
        );

        std::fs::write(official_cache_path(dir.path()), &text).unwrap();
        state.official_seq = 0;
        write_state(dir.path(), &state).unwrap();
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            bundled_official(),
            "a cache with no signature line is refused"
        );
    }

    #[test]
    fn the_catalog_and_its_signature_are_cached_as_one_file() {
        let signer = Signer25519::new(12, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let text = catalog(6, "2027-01-01T00:00:00Z", "0.9.4");
        ingest_official_catalog(
            dir.path(),
            &text,
            Some(&signer.sign(&text)),
            &signer.ring,
            now(),
        )
        .unwrap();
        let names: Vec<String> = std::fs::read_dir(marketplace_dir(dir.path()))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.ends_with(".sig")),
            "{names:?}"
        );
        let sealed = std::fs::read_to_string(official_cache_path(dir.path())).unwrap();
        assert_eq!(sealed, format!("{}\n{text}", signer.sign(&text)));
    }

    #[test]
    fn an_expired_cached_catalog_falls_back_to_the_bundled_pin() {
        let signer = Signer25519::new(14, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let text = catalog(7, "2026-12-20T00:00:00Z", "0.9.4");
        let ingested = ingest_official_catalog(
            dir.path(),
            &text,
            Some(&signer.sign(&text)),
            &signer.ring,
            now(),
        )
        .unwrap();
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            ingested
        );
        let later: Timestamp = "2026-12-21T00:00:00Z".parse().unwrap();
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, later),
            bundled_official()
        );
    }

    fn bundled_entry(version: &str, sha: char, trusted: &[char]) -> PinEntry {
        PinEntry {
            name: "cli".into(),
            title: "Command Line (bundled)".into(),
            icon: "terminal.fill".into(),
            version: version.into(),
            sha256: sha.to_string().repeat(64),
            trusted: trusted.iter().map(|c| c.to_string().repeat(64)).collect(),
            preselected: true,
            blurb: "bundled".into(),
            file: Some(format!("cli-plugin-{version}.tar.gz")),
            url: Some(format!("https://bundled.example/cli-{version}.tar.gz")),
            reserved_programs: vec!["ardia".into(), "ardia-bundled".into()],
            example: Some("ardia tabs".into()),
            legacy_install: None,
            v3: true,
        }
    }

    fn network_pins(version: &str) -> Vec<PinEntry> {
        parse_pin(&catalog(8, "2027-01-01T00:00:00Z", version))
    }

    fn revocations(yanked: &[char], killed: &[char]) -> Revocations {
        let mut revoked = Revocations::default();
        for sha in yanked {
            revoked.add(sha.to_string().repeat(64), Some("yank"));
        }
        for sha in killed {
            revoked.add(sha.to_string().repeat(64), Some("kill"));
        }
        revoked
    }

    fn only_cli(pins: Vec<PinEntry>) -> PinEntry {
        assert_eq!(pins.len(), 1, "{pins:?}");
        pins.into_iter().next().unwrap()
    }

    #[test]
    fn an_older_network_catalog_never_downgrades_the_bundled_pin() {
        let bundled = bundled_entry("0.9.0", 'b', &['c']);
        let cli = only_cli(merge_pins(
            vec![bundled.clone()],
            network_pins("0.0.1"),
            &Revocations::default(),
        ));
        assert_eq!(cli.version, "0.9.0");
        assert_eq!(cli.sha256, bundled.sha256);
        assert_eq!(cli.url, bundled.url);
        assert!(
            cli.trusts(&"a".repeat(64)),
            "the network's pinned build stays trusted"
        );
        assert!(cli.trusts(&"c".repeat(64)));
    }

    #[test]
    fn a_newer_network_catalog_wins_and_keeps_trusting_the_bundled_builds() {
        let bundled = bundled_entry("0.9.0", 'b', &['c']);
        let cli = only_cli(merge_pins(
            vec![bundled.clone()],
            network_pins("99.0.0"),
            &Revocations::default(),
        ));
        assert_eq!(cli.version, "99.0.0");
        assert_eq!(cli.sha256, "a".repeat(64));
        assert!(cli.trusts(&bundled.sha256));
        assert!(cli.trusts(&"c".repeat(64)));
    }

    #[test]
    fn an_equal_version_keeps_the_bundled_metadata_and_trusts_both_builds() {
        let bundled = bundled_entry("0.9.1", 'b', &['c']);
        let cli = only_cli(merge_pins(
            vec![bundled.clone()],
            network_pins("0.9.1"),
            &Revocations::default(),
        ));
        assert_eq!(cli.title, bundled.title);
        assert_eq!(cli.reserved_programs, bundled.reserved_programs);
        assert_eq!(cli.example, bundled.example);
        assert_eq!(cli.sha256, bundled.sha256);
        assert!(cli.trusts(&"a".repeat(64)));
        assert!(cli.trusts(&"c".repeat(64)));
    }

    #[test]
    fn a_killed_bundled_build_is_untrusted_and_the_network_pin_takes_over() {
        let bundled = bundled_entry("0.9.0", 'b', &['c']);
        let cli = only_cli(merge_pins(
            vec![bundled.clone()],
            network_pins("0.0.1"),
            &revocations(&[], &['b', 'c']),
        ));
        assert_eq!(cli.version, "0.0.1", "the killed bundled build can't win");
        assert!(!cli.trusts(&bundled.sha256));
        assert!(!cli.trusts(&"c".repeat(64)));
        assert!(
            merge_pins(vec![bundled], Vec::new(), &revocations(&[], &['b'])).is_empty(),
            "with nothing else to offer a killed build leaves the catalog"
        );
    }

    #[test]
    fn a_yanked_bundled_build_stays_trusted_but_is_no_longer_offered() {
        let bundled = bundled_entry("0.9.0", 'b', &['c']);
        let alone = only_cli(merge_pins(
            vec![bundled.clone()],
            Vec::new(),
            &revocations(&['b'], &[]),
        ));
        assert!(
            alone.trusts(&bundled.sha256),
            "installed copies keep working"
        );
        assert!(alone.trusts(&"c".repeat(64)));
        assert_eq!((alone.url, alone.file), (None, None), "fresh installs stop");

        let replaced = only_cli(merge_pins(
            vec![bundled.clone()],
            network_pins("0.0.1"),
            &revocations(&['b'], &[]),
        ));
        assert_eq!(
            replaced.version, "0.0.1",
            "an offered build beats a yanked one"
        );
        assert!(replaced.url.is_some());
        assert!(replaced.trusts(&bundled.sha256));

        let mut both = revocations(&['b'], &[]);
        both.add("b".repeat(64), Some("kill"));
        both.add("b".repeat(64), Some("yank"));
        assert!(
            both.killed.contains(&"b".repeat(64)) && both.yanked.is_empty(),
            "kill wins"
        );
    }

    #[test]
    fn a_yank_in_a_signed_catalog_keeps_the_pin_trusted_and_a_kill_drops_it() {
        let signer = Signer25519::new(17, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let ingest = |seq: u64, severity: &str| {
            let mut doc: Value =
                serde_json::from_str(&catalog(seq, "2027-01-01T00:00:00Z", "0.9.1")).unwrap();
            doc["revoked"] =
                json!([{"name": "cli", "sha256": "a".repeat(64), "severity": severity}]);
            let text = doc.to_string();
            let envelope = verified_envelope(&text, &signer.sign(&text), &signer.ring).unwrap();
            let network = apply_revocations(parse_pin(&envelope.payload_json), &envelope.revoked);
            ingest_official_catalog(
                dir.path(),
                &text,
                Some(&signer.sign(&text)),
                &signer.ring,
                now(),
            )
            .unwrap();
            network
        };
        let yanked = only_cli(ingest(2, "yank"));
        assert!(yanked.trusts(&"a".repeat(64)));
        assert_eq!(yanked.url, None);
        assert!(ingest(3, "kill").is_empty());
    }

    #[test]
    fn a_rotated_key_starts_its_own_sequence() {
        let first = Signer25519::new(21, "official-2026");
        let second = Signer25519::new(22, "official-2027");
        let ring: Vec<TrustedKey> = first.ring.iter().chain(&second.ring).cloned().collect();
        let dir = tempfile::tempdir().unwrap();
        let ingest = |signer: &Signer25519, seq: u64, version: &str| {
            let text = catalog(seq, "2027-01-01T00:00:00Z", version)
                .replace("official-test", &signer.ring[0].key_id);
            ingest_official_catalog(dir.path(), &text, Some(&signer.sign(&text)), &ring, now())
        };
        ingest(&first, 900, "0.9.1").unwrap();
        assert!(
            ingest(&first, 899, "0.9.0")
                .unwrap_err()
                .contains("rollback")
        );
        ingest(&second, 1, "0.9.2").unwrap();
        let state = read_state(dir.path());
        assert_eq!(state.official_seq, 1);
        assert_eq!(state.official_key_id.as_deref(), Some("official-2027"));
        assert!(state.retired_official_keys.contains("official-2026"));
        assert!(
            ingest(&first, 900, "0.9.1")
                .unwrap_err()
                .contains("retired")
        );
        assert!(
            ingest(&first, 901, "0.9.9")
                .unwrap_err()
                .contains("retired")
        );
        assert_eq!(
            read_state(dir.path()).official_key_id.as_deref(),
            Some("official-2027")
        );
        assert!(
            ingest(&second, 1, "0.9.3")
                .unwrap_err()
                .contains("already seen")
        );
        ingest(&second, 2, "0.9.3").unwrap();
        assert_eq!(
            official_catalog_with(dir.path(), &ring, now()),
            ingest(&second, 2, "0.9.3").unwrap()
        );

        let fresh = tempfile::tempdir().unwrap();
        let fresh_ingest = |signer: &Signer25519, seq: u64, version: &str| {
            let text = catalog(seq, "2027-01-01T00:00:00Z", version)
                .replace("official-test", &signer.ring[0].key_id);
            ingest_official_catalog(fresh.path(), &text, Some(&signer.sign(&text)), &ring, now())
        };
        fresh_ingest(&second, 1, "0.9.2").unwrap();
        assert!(
            fresh_ingest(&first, 999, "0.9.1")
                .unwrap_err()
                .contains("older")
        );
    }

    #[test]
    fn revoked_shas_leave_the_pin() {
        let signer = Signer25519::new(13, "official-test");
        let dir = tempfile::tempdir().unwrap();
        let mut doc: Value =
            serde_json::from_str(&catalog(2, "2027-01-01T00:00:00Z", "0.9.1")).unwrap();
        doc["revoked"] = json!([{"name": "cli", "sha256": "a".repeat(64), "severity": "kill", "reason": "bad", "createdAt": NOW}]);
        let text = doc.to_string();
        let official = ingest_official_catalog(
            dir.path(),
            &text,
            Some(&signer.sign(&text)),
            &signer.ring,
            now(),
        )
        .unwrap();
        assert_eq!(official.pins, bundled_pin());
        assert!(official.pins.iter().all(|e| !e.trusts(&"a".repeat(64))));
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()).pins,
            bundled_pin()
        );
    }

    #[test]
    fn fetches_with_the_catalog_signature_header_from_a_loopback_marketplace() {
        let signer = Signer25519::new(7, "official-test");
        let body = catalog(3, "2027-01-01T00:00:00Z", "0.9.1");
        let sig_header = signer.sign(&body);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let served = body;
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = stream.read(&mut req);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Ardia-Catalog-Signature: {sig_header}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                served.len(),
                served
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let url = format!("http://{addr}/api/plugins/v1/official/catalog.json");
        let official = fetch_official_catalog_from(dir.path(), &url, &signer.ring, now()).unwrap();
        server.join().unwrap();
        assert_eq!(read_state(dir.path()).official_seq, 3);
        assert_eq!(
            official_catalog_with(dir.path(), &signer.ring, now()),
            official
        );
    }
}
