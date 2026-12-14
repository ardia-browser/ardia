use super::*;

pub type MutationSubmitted = Rc<dyn Fn()>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebKitWritten {
    pub landed_cookies: Option<Base>,
    pub cookies: u64,
    pub removed: u64,
    pub storage: u64,
    pub foreign_drm_removed: u64,
    pub storage_origins: HashSet<String>,
    pub replace_missing: BTreeMap<String, Base>,
    pub replace_landed: BTreeMap<String, Base>,
}

pub fn verified_cookie_writes(
    set: &[PageCookie],
    remove: &[PageCookie],
    cookies: &[PageCookie],
    now_seconds: f64,
) -> WebKitWritten {
    let actual = cookie_map(cookies, now_seconds);
    let mut landed = Base::new();
    let mut result = WebKitWritten::default();
    for cookie in set {
        let key = cookie_key(cookie);
        if let Some(found) = actual.get(&key)
            && found.value == cookie.value
        {
            result.cookies += 1;
            landed.insert(key, cookie_fingerprint(found));
        }
    }
    for cookie in remove {
        let key = cookie_key(cookie);
        if let Some(found) = actual.get(&key) {
            landed.insert(key, cookie_fingerprint(found));
        } else {
            result.removed += 1;
        }
    }
    result.landed_cookies = Some(landed);
    result
}

#[cfg(any(target_os = "macos", test, feature = "test-hooks"))]
pub async fn write_webkit_storage<F: Future<Output = StorageWriteResult>>(
    mut result: WebKitWritten,
    storage: BTreeMap<String, StorageChange>,
    still: impl Fn() -> bool,
    mut write: impl FnMut(&str, &StorageChange) -> F,
) -> WebKitWritten {
    for (origin, change) in storage {
        if !still() {
            break;
        }
        let wanted = change.wanted_count();
        if wanted == 0 {
            continue;
        }
        let outcome = write(&origin, &change).await;
        result.storage += outcome.applied;
        result.foreign_drm_removed += outcome.foreign_removed;
        if !outcome.replace_missing.is_empty() || !outcome.replace_landed.is_empty() {
            let planned: HashMap<&str, &str> = change
                .replace_if
                .iter()
                .map(|(k, _, value)| (k.as_str(), value.as_str()))
                .collect();
            let collect = |keys: Vec<String>| -> Base {
                keys.into_iter()
                    .filter_map(|k| planned.get(k.as_str()).map(|v| (k, storage_fingerprint(v))))
                    .collect()
            };
            let missing = collect(outcome.replace_missing);
            if !missing.is_empty() {
                result.replace_missing.insert(origin.clone(), missing);
            }
            let landed = collect(outcome.replace_landed);
            if !landed.is_empty() {
                result.replace_landed.insert(origin.clone(), landed);
            }
        }
        if outcome.satisfied >= wanted {
            result.storage_origins.insert(origin);
        }
    }
    result
}
