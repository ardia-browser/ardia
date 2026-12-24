use std::collections::HashMap;

pub const DEFAULT_PORT: u16 = 4321;
pub const DEFAULT_QUOTA_BYTES: u64 = 50 * 1024 * 1024;
pub const DEFAULT_RETENTION_DAYS: u64 = 365;
pub const DEFAULT_MAX_BLOB_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_INLINE_MAX_BYTES: usize = 64 * 1024;
pub const DEFAULT_MAX_DEVICES: usize = 32;
pub const DEFAULT_MAX_SCOPES: usize = 64;
pub const DEFAULT_RATE_LIMIT_PER_MIN: u32 = 240;
pub const DEFAULT_PAIR_RATE_PER_MIN: u32 = 20;
pub const DEFAULT_PG_POOL_SIZE: usize = 16;
pub const DEFAULT_ENTITLEMENT_GRACE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
pub const DEFAULT_ENTITLEMENT_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
pub const DEFAULT_STRIPE_API_BASE: &str = "https://api.stripe.com";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid relay configuration: {0}")]
pub struct ConfigError(pub String);

#[derive(Debug, Clone)]
pub struct StripeConfig {
    pub secret_key: String,
    pub webhook_secret: String,
    pub price_id: String,
    pub success_url: String,
    pub cancel_url: String,
    pub portal_return_url: String,
    pub api_base: String,
    pub tier: String,
}

#[derive(Debug, Clone)]
pub struct RelayConfig {
    pub host: String,
    pub port: u16,
    pub public_url: String,
    pub database_url: Option<String>,
    pub objects_url: Option<String>,
    pub client_ip_header: Option<String>,
    pub quota_bytes: u64,
    pub retention_days: u64,
    pub max_blob_bytes: usize,
    pub inline_max_bytes: usize,
    pub max_devices: usize,
    pub max_scopes: usize,
    pub rate_limit_per_min: u32,
    pub pair_rate_per_min: u32,
    pub pg_pool_size: usize,
    pub entitlement_pubkey: Option<String>,
    pub entitlement_signing_key: Option<String>,
    pub entitlement_grace_ms: i64,
    pub entitlement_ttl_ms: i64,
    pub stripe: Option<StripeConfig>,
    pub allow_memory_store: bool,
}

impl RelayConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let map: HashMap<String, String> = std::env::vars().collect();
        Self::from_map(&map)
    }

    pub fn from_map(env: &HashMap<String, String>) -> Result<Self, ConfigError> {
        let host = env
            .get("HOST")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "0.0.0.0".to_owned());
        let port = parse_opt(env, "PORT", DEFAULT_PORT)?;
        let public_url = env
            .get("RELAY_PUBLIC_URL")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("http://127.0.0.1:{port}"));
        if !public_url.starts_with("https://") && !is_loopback_http(&public_url) {
            return Err(ConfigError(
                "RELAY_PUBLIC_URL must use https:// (or http:// on loopback)".to_owned(),
            ));
        }

        let database_url = resolve_database_url(env)?;
        let allow_memory_store = env
            .get("RELAY_MEMORY_STORE")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        if database_url.is_none() && !allow_memory_store {
            return Err(ConfigError(
                "DATABASE_URL (or PGHOST/PGUSER/PGPASSWORD/PGDATABASE) is required unless RELAY_MEMORY_STORE=1"
                    .to_owned(),
            ));
        }

        let objects_url = env
            .get("OBJECTS_URL")
            .cloned()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                env.get("OBJECTS_HOST")
                    .filter(|s| !s.is_empty())
                    .map(|h| format!("http://{h}:8888"))
            });

        let client_ip_header = env
            .get("RELAY_CLIENT_IP_HEADER")
            .cloned()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());

        let mut entitlement_pubkey = env
            .get("RELAY_ENTITLEMENT_PUBKEY")
            .cloned()
            .filter(|s| !s.is_empty());
        if let Some(pk) = &entitlement_pubkey
            && crate::auth::decode_verifying_key(pk).is_none()
        {
            return Err(ConfigError(
                "RELAY_ENTITLEMENT_PUBKEY is not a valid base64url Ed25519 public key".to_owned(),
            ));
        }
        let entitlement_signing_key = env
            .get("RELAY_ENTITLEMENT_SIGNING_KEY")
            .cloned()
            .filter(|s| !s.is_empty());
        if let Some(sk_b64) = &entitlement_signing_key {
            let Some(sk) = crate::auth::decode_signing_key(sk_b64) else {
                return Err(ConfigError(
                    "RELAY_ENTITLEMENT_SIGNING_KEY is not a valid base64url Ed25519 signing key"
                        .to_owned(),
                ));
            };
            let derived = crate::auth::encode_verifying_key(&sk.verifying_key());
            match &entitlement_pubkey {
                Some(explicit) if explicit != &derived => {
                    return Err(ConfigError(
                        "RELAY_ENTITLEMENT_PUBKEY does not match RELAY_ENTITLEMENT_SIGNING_KEY"
                            .to_owned(),
                    ));
                }
                None => entitlement_pubkey = Some(derived),
                Some(_) => {}
            }
        }

        let public_url = public_url.trim_end_matches('/').to_owned();
        let stripe = parse_stripe_config(env, &public_url, entitlement_signing_key.is_some())?;

        Ok(RelayConfig {
            host,
            port,
            public_url,
            database_url,
            objects_url,
            client_ip_header,
            quota_bytes: parse_opt(env, "RELAY_QUOTA_BYTES", DEFAULT_QUOTA_BYTES)?,
            retention_days: parse_opt(env, "RELAY_RETENTION_DAYS", DEFAULT_RETENTION_DAYS)?,
            max_blob_bytes: parse_opt(env, "RELAY_MAX_BLOB_BYTES", DEFAULT_MAX_BLOB_BYTES)?,
            inline_max_bytes: parse_opt(env, "RELAY_INLINE_MAX_BYTES", DEFAULT_INLINE_MAX_BYTES)?,
            max_devices: parse_opt(env, "RELAY_MAX_DEVICES", DEFAULT_MAX_DEVICES)?,
            max_scopes: parse_opt(env, "RELAY_MAX_SCOPES", DEFAULT_MAX_SCOPES)?,
            rate_limit_per_min: parse_opt(
                env,
                "RELAY_RATE_LIMIT_PER_MIN",
                DEFAULT_RATE_LIMIT_PER_MIN,
            )?,
            pair_rate_per_min: parse_opt(
                env,
                "RELAY_PAIR_RATE_PER_MIN",
                DEFAULT_PAIR_RATE_PER_MIN,
            )?,
            pg_pool_size: parse_opt(env, "RELAY_PG_POOL_SIZE", DEFAULT_PG_POOL_SIZE)?,
            entitlement_pubkey,
            entitlement_signing_key,
            entitlement_grace_ms: parse_opt(
                env,
                "RELAY_ENTITLEMENT_GRACE_MS",
                DEFAULT_ENTITLEMENT_GRACE_MS,
            )?,
            entitlement_ttl_ms: parse_opt(
                env,
                "RELAY_ENTITLEMENT_TTL_MS",
                DEFAULT_ENTITLEMENT_TTL_MS,
            )?,
            stripe,
            allow_memory_store,
        })
    }

    pub fn for_tests(public_url: String) -> Self {
        RelayConfig {
            host: "127.0.0.1".to_owned(),
            port: 0,
            public_url: public_url.trim_end_matches('/').to_owned(),
            database_url: None,
            objects_url: None,
            client_ip_header: None,
            quota_bytes: DEFAULT_QUOTA_BYTES,
            retention_days: DEFAULT_RETENTION_DAYS,
            max_blob_bytes: DEFAULT_MAX_BLOB_BYTES,
            inline_max_bytes: DEFAULT_INLINE_MAX_BYTES,
            max_devices: DEFAULT_MAX_DEVICES,
            max_scopes: DEFAULT_MAX_SCOPES,
            rate_limit_per_min: 10_000,
            pair_rate_per_min: 1_000,
            pg_pool_size: DEFAULT_PG_POOL_SIZE,
            entitlement_pubkey: None,
            entitlement_signing_key: None,
            entitlement_grace_ms: DEFAULT_ENTITLEMENT_GRACE_MS,
            entitlement_ttl_ms: DEFAULT_ENTITLEMENT_TTL_MS,
            stripe: None,
            allow_memory_store: true,
        }
    }
}

fn parse_stripe_config(
    env: &HashMap<String, String>,
    public_url: &str,
    has_signing_key: bool,
) -> Result<Option<StripeConfig>, ConfigError> {
    let secret_key = env
        .get("RELAY_STRIPE_SECRET_KEY")
        .cloned()
        .filter(|s| !s.is_empty());
    let webhook_secret = env
        .get("RELAY_STRIPE_WEBHOOK_SECRET")
        .cloned()
        .filter(|s| !s.is_empty());
    let price_id = env
        .get("RELAY_STRIPE_PRICE_ID")
        .cloned()
        .filter(|s| !s.is_empty());
    if secret_key.is_none() && webhook_secret.is_none() && price_id.is_none() {
        return Ok(None);
    }
    let secret_key = secret_key.ok_or_else(|| {
        ConfigError("RELAY_STRIPE_SECRET_KEY is required when Stripe billing is enabled".to_owned())
    })?;
    let webhook_secret = webhook_secret.ok_or_else(|| {
        ConfigError(
            "RELAY_STRIPE_WEBHOOK_SECRET is required when Stripe billing is enabled".to_owned(),
        )
    })?;
    let price_id = price_id.ok_or_else(|| {
        ConfigError("RELAY_STRIPE_PRICE_ID is required when Stripe billing is enabled".to_owned())
    })?;
    if !has_signing_key {
        return Err(ConfigError(
            "RELAY_ENTITLEMENT_SIGNING_KEY is required when Stripe billing is enabled".to_owned(),
        ));
    }
    let success_url = env
        .get("RELAY_STRIPE_SUCCESS_URL")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{public_url}/billing/success"));
    let cancel_url = env
        .get("RELAY_STRIPE_CANCEL_URL")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{public_url}/billing/cancel"));
    let portal_return_url = env
        .get("RELAY_STRIPE_PORTAL_RETURN_URL")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{public_url}/billing/success"));
    let api_base = env
        .get("RELAY_STRIPE_API_BASE")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_STRIPE_API_BASE.to_owned())
        .trim_end_matches('/')
        .to_owned();
    for (name, url) in [
        ("RELAY_STRIPE_SUCCESS_URL", &success_url),
        ("RELAY_STRIPE_CANCEL_URL", &cancel_url),
        ("RELAY_STRIPE_PORTAL_RETURN_URL", &portal_return_url),
        ("RELAY_STRIPE_API_BASE", &api_base),
    ] {
        if !url.starts_with("https://") && !is_loopback_http(url) {
            return Err(ConfigError(format!(
                "{name} must use https:// (or http:// on loopback)"
            )));
        }
    }
    let tier = env
        .get("RELAY_STRIPE_TIER")
        .cloned()
        .filter(|s| !s.is_empty() && s.len() <= 32)
        .unwrap_or_else(|| "pro".to_owned());
    Ok(Some(StripeConfig {
        secret_key,
        webhook_secret,
        price_id,
        success_url,
        cancel_url,
        portal_return_url,
        api_base,
        tier,
    }))
}

fn parse_opt<T: std::str::FromStr>(
    env: &HashMap<String, String>,
    key: &str,
    default: T,
) -> Result<T, ConfigError> {
    match env.get(key).filter(|s| !s.is_empty()) {
        None => Ok(default),
        Some(raw) => raw
            .parse::<T>()
            .map_err(|_| ConfigError(format!("{key} has invalid value"))),
    }
}

fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn resolve_database_url(env: &HashMap<String, String>) -> Result<Option<String>, ConfigError> {
    if let Some(url) = env.get("DATABASE_URL").filter(|s| !s.is_empty()) {
        return Ok(Some(url.clone()));
    }
    let Some(host) = env.get("PGHOST").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let port = env
        .get("PGPORT")
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .unwrap_or("5432");
    let user = env
        .get("PGUSER")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConfigError("PGUSER is required with PGHOST".to_owned()))?;
    let password = env
        .get("PGPASSWORD")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConfigError("PGPASSWORD is required with PGHOST".to_owned()))?;
    let db = env
        .get("PGDATABASE")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConfigError("PGDATABASE is required with PGHOST".to_owned()))?;
    Ok(Some(format!(
        "postgres://{user}:{password}@{host}:{port}/{db}"
    )))
}
