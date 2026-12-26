use super::{APP_SCOPE, Scopes, SyncEngine, links, profile_scope, summary};
use ardia_state::sync::SyncDoc;
use ardia_state::sync_engine::scope::RetirementDelegation;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const KEY: &str = "localICloudRetirementV1";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pair {
    version: u8,
    folder: String,
    chain: String,
    publisher: String,
    cleaner: String,
    scopes: Vec<String>,
}

fn mac_os(label: Option<&str>) -> bool {
    label.is_some_and(|s| s == "macOS" || s.starts_with("macOS "))
}

fn pair_for(doc: &SyncDoc, chain: &str, publisher: &str) -> Option<Pair> {
    if !doc.enabled || doc.device_id.as_deref() != Some(publisher) {
        return None;
    }
    let p: Pair = serde_json::from_value(doc.extra.get(KEY)?.clone()).ok()?;
    (p.version == 1
        && p.chain == chain
        && !chain.is_empty()
        && p.publisher == publisher
        && !p.cleaner.is_empty()
        && p.cleaner != publisher
        && doc.folder.as_deref() == Some(p.folder.as_str()))
    .then_some(p)
}

pub(super) fn for_scope(
    doc: &SyncDoc,
    chain_path: &Path,
    publisher: &str,
    scope: &str,
) -> Option<RetirementDelegation> {
    if !cfg!(windows) {
        return None;
    }
    let chain = chain_path.file_name()?.to_str()?;
    let p = pair_for(doc, chain, publisher)?;
    if chain_path.parent() != Some(Path::new(&p.folder)) {
        return None;
    }
    p.scopes
        .iter()
        .any(|s| s == scope)
        .then(|| RetirementDelegation {
            scope: scope.into(),
            from: publisher.into(),
            to: p.cleaner,
        })
}

// Require a registered Apple root, never just a folder named iCloudDrive. This
// is evaluated on enrollment and summary publication, not for every file.
#[cfg(windows)]
fn registered_icloud_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(k) =
        windows_registry::CURRENT_USER.open(r"Software\Apple Inc.\Internet Services\iCloudDrive")
        && let Ok(s) = k.get_string("Path")
    {
        roots.push(PathBuf::from(s));
    }
    if let Ok(reg) = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager")
        && let Ok(keys) = reg.keys()
    {
        for name in keys.filter(|n| {
            n.split('!')
                .next()
                .is_some_and(|p| p.eq_ignore_ascii_case("iCloudDrive"))
        }) {
            if let Ok(sub) = reg.open(format!("{name}\\UserSyncRoots"))
                && let Ok(values) = sub.values()
            {
                for (n, _) in values {
                    if let Ok(s) = sub.get_string(n) {
                        roots.push(PathBuf::from(s));
                    }
                }
            }
        }
    }
    roots
}
fn rooted(folder: &Path, roots: &[PathBuf]) -> bool {
    // Don't touch unrelated network shares just to render a disabled control.
    if !roots.iter().any(|r| folder.starts_with(r) && folder != r) {
        return false;
    }
    let Ok(folder) = std::fs::canonicalize(folder) else {
        return false;
    };
    roots
        .iter()
        .filter_map(|r| std::fs::canonicalize(r).ok())
        .any(|r| folder != r && folder.starts_with(r))
}
pub(super) fn offered(doc: &SyncDoc) -> bool {
    #[cfg(windows)]
    {
        static ROOTS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
        doc.enabled
            && doc
                .folder
                .as_deref()
                .and_then(crate::cloud_folders::validated_cloud_root)
                .is_some_and(|p| rooted(&p, ROOTS.get_or_init(registered_icloud_roots)))
    }
    #[cfg(not(windows))]
    {
        let _ = doc;
        false
    }
}
// The UI publishes on every sync status transition. Cache eligibility for the
// currently displayed folder; the actual activation still rechecks offered().
pub(super) fn offered_for_display(doc: &SyncDoc) -> bool {
    #[cfg(windows)]
    {
        use std::time::{Duration, Instant};
        static LAST: std::sync::Mutex<Option<(String, Instant, bool)>> =
            std::sync::Mutex::new(None);
        let Some(path) = doc.folder.as_deref().filter(|_| doc.enabled) else {
            return false;
        };
        if let Ok(cache) = LAST.lock()
            && let Some((last, when, result)) = cache.as_ref()
            && last == path
            && when.elapsed() < Duration::from_secs(60)
        {
            return *result;
        }
        let yes = offered(doc);
        if let Ok(mut cache) = LAST.lock() {
            *cache = Some((path.to_owned(), Instant::now(), yes));
        }
        yes
    }
    #[cfg(not(windows))]
    {
        let _ = doc;
        false
    }
}

pub(super) fn current(doc: &SyncDoc, chain: Option<&str>) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    pair_for(doc, chain?, doc.device_id.as_deref()?).map(|p| p.cleaner)
}
fn eligible(scopes: &Scopes, doc: &SyncDoc, id: &str) -> bool {
    doc.device_id.as_deref() != Some(id)
        && !links::device_being_removed(doc, scopes, id)
        && summary::device_records(scopes).iter().any(|(k, r)| {
            k == id
                && mac_os(r.get("os").and_then(|x| x.as_str()))
                && r.get("k").and_then(|x| x.as_str()) != Some("phone")
        })
}
impl SyncEngine {
    pub fn set_icloud_retirement_mac(&self, to: Option<&str>) -> bool {
        self.set_icloud_retirement_mac_if(to, offered)
    }
    pub(super) fn set_icloud_retirement_mac_if(
        &self,
        to: Option<&str>,
        confirmed_provider: impl FnOnce(&SyncDoc) -> bool,
    ) -> bool {
        if !cfg!(windows) {
            return false;
        }
        let chain = self.keys.keys().map(|k| k.chain_tag().to_string());
        self.edit_doc_saved(|doc, scopes| {
            let Some(id) = to else {
                return doc.extra.shift_remove(KEY).is_some();
            };
            if !confirmed_provider(doc) || !eligible(scopes, doc, id) {
                return false;
            }
            let (Some(chain), Some(from), Some(folder)) =
                (chain, doc.device_id.clone(), doc.folder.clone())
            else {
                return false;
            };
            let mut names = vec![APP_SCOPE.to_owned()];
            names.extend(
                doc.profiles
                    .values()
                    .filter(|p| p.enabled)
                    .map(|p| profile_scope(&p.sync_id)),
            );
            names.sort();
            names.dedup();
            let p = Pair {
                version: 1,
                folder,
                chain,
                publisher: from,
                cleaner: id.into(),
                scopes: names,
            };
            let Ok(value) = serde_json::to_value(p) else {
                return false;
            };
            doc.extra.insert(KEY.into(), value);
            true
        })
        .unwrap_or(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_only_reported_mac_os() {
        assert!(mac_os(Some("macOS 27.2")));
        assert!(!mac_os(Some("Windows 11")));
        assert!(!mac_os(None));
    }
    #[cfg(windows)]
    #[test]
    fn delegation_is_local_to_vault_actor_and_scope() {
        let mut doc = SyncDoc {
            enabled: true,
            device_id: Some("W".into()),
            folder: Some("test-vault".into()),
            ..Default::default()
        };
        assert!(for_scope(&doc, &PathBuf::from("test-vault").join("chain"), "W", "app").is_none());
        let p = Pair {
            version: 1,
            folder: "test-vault".into(),
            chain: "chain".into(),
            publisher: "W".into(),
            cleaner: "M".into(),
            scopes: vec!["app".into()],
        };
        doc.extra
            .insert(KEY.into(), serde_json::to_value(p).unwrap());
        assert!(for_scope(&doc, &PathBuf::from("test-vault").join("chain"), "W", "app").is_some());
        assert!(for_scope(&doc, &PathBuf::from("test-vault").join("other"), "W", "app").is_none());
        assert!(for_scope(&doc, &PathBuf::from("test-vault").join("chain"), "X", "app").is_none());
        assert!(for_scope(&doc, &PathBuf::from("foreign").join("chain"), "W", "app").is_none());
        assert!(
            for_scope(
                &doc,
                &PathBuf::from("test-vault").join("chain"),
                "W",
                "p:new"
            )
            .is_none()
        );
        doc.folder = Some("other".into());
        assert!(for_scope(&doc, &PathBuf::from("test-vault").join("chain"), "W", "app").is_none());
    }
}
