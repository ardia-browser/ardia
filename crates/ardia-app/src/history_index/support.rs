use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ardia_browsing_core::history_index::{DEFAULT_RETENTION_DAYS, clamp_indexed_text};
use ardia_crypto::{Backend, Crypto, KEY_BYTES};
use ardia_state::TabId;
use ardia_storage::full_text::{FullTextWorker, OwnedIndexDocument};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use parking_lot::Mutex;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::page_world::PageWorld;
use crate::secrets::{SecretRead, SecretStore};

pub const DB_FILE_NAME: &str = "HistoryFullText.db";
pub const KEY_ACCOUNT: &str = "history-full-text-index-key";
pub const CAPTURE_IDLE_DELAY: Duration = Duration::from_millis(1200);
pub const CAPTURE_DEADLINE: Duration = Duration::from_millis(2500);
pub(super) const MAX_OPENING_DOCS: usize = 16;

pub(super) const HISTORY_INDEX_WORLD: PageWorld = PageWorld {
    name: "ardia-history-index",
    deadline: CAPTURE_DEADLINE,
};

const EXTRACT_EXPR: &str = r#"(() => {
  const ct = String(document.contentType || "").toLowerCase();
  if (ct && ct !== "text/html" && ct !== "application/xhtml+xml" && ct !== "text/plain") return { skip: true };
  const nav = performance.getEntriesByType && performance.getEntriesByType("navigation")[0];
  if (nav && typeof nav.responseStatus === "number" && nav.responseStatus >= 400) return { skip: true };
  const metas = document.querySelectorAll('meta[http-equiv]');
  for (let i = 0; i < metas.length; i++) {
    const eq = (metas[i].getAttribute("http-equiv") || "").toLowerCase();
    const val = (metas[i].getAttribute("content") || "").toLowerCase();
    if (eq === "cache-control" && val.includes("no-store")) return { skip: true };
  }
  if (document.querySelector('input[type="password"]')) return { skip: true };
  const root = document.body || document.documentElement;
  if (!root) return { skip: true };
  const skipTags = { SCRIPT: 1, STYLE: 1, NOSCRIPT: 1, TEMPLATE: 1, SVG: 1, TEXTAREA: 1, INPUT: 1, SELECT: 1, OPTION: 1 };
  const enc = new TextEncoder();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const parts = [];
  let bytes = 0;
  let nodes = 0;
  let node;
  while ((node = walker.nextNode()) && nodes < 4000 && bytes < 131072) {
    nodes++;
    const parent = node.parentElement;
    if (!parent || skipTags[parent.tagName] || parent.hidden || parent.getAttribute("aria-hidden") === "true") continue;
    const text = (node.nodeValue || "").trim();
    if (!text) continue;
    const room = 131072 - bytes;
    if (room <= 0) break;
    const len = enc.encode(text).length;
    if (len <= room) {
      parts.push(text);
      bytes += len + 1;
    } else {
      let lo = 0, hi = text.length;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (enc.encode(text.slice(0, mid)).length <= room) lo = mid; else hi = mid - 1;
      }
      if (lo > 0) parts.push(text.slice(0, lo));
      bytes = 131072;
      break;
    }
  }
  return { skip: false, title: String(document.title || "").slice(0, 512), text: parts.join(" ") };
})()"#;

pub fn chromium_extract_script() -> String {
    format!("JSON.stringify({EXTRACT_EXPR})")
}

pub fn webkit_extract_script() -> String {
    format!(r#"post("result", JSON.stringify({EXTRACT_EXPR}))"#)
}

pub(super) enum DeferredPurge {
    Urls {
        profile: String,
        urls: Vec<String>,
    },
    Range {
        profile: String,
        since_ms: Option<i64>,
        until_ms: i64,
    },
    Profile(String),
}

pub struct HistoryIndexHost {
    pub(super) enabled: bool,
    pub(super) opening: bool,
    pub(super) wipe_pending: bool,
    pub(super) epoch: u64,
    pub(super) retention_days: u32,
    pub(super) excluded_sites: HashSet<String>,
    pub(super) worker: Option<Arc<FullTextWorker>>,
    pub(super) capture_generations: HashMap<TabId, u64>,
    pub(super) next_capture: u64,
    pub(super) opening_docs: Vec<OwnedIndexDocument>,
    pub(super) opening_purges: Vec<DeferredPurge>,
    pub(super) io_gate: Arc<Mutex<()>>,
}

impl Default for HistoryIndexHost {
    fn default() -> Self {
        Self {
            enabled: false,
            opening: false,
            wipe_pending: false,
            epoch: 0,
            retention_days: DEFAULT_RETENTION_DAYS,
            excluded_sites: HashSet::new(),
            worker: None,
            capture_generations: HashMap::new(),
            next_capture: 0,
            opening_docs: Vec::new(),
            opening_purges: Vec::new(),
            io_gate: Arc::new(Mutex::new(())),
        }
    }
}

pub fn db_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DB_FILE_NAME)
}

pub fn load_or_create_master_key(
    data_dir: Option<&Path>,
    scratch: bool,
) -> Option<Zeroizing<[u8; KEY_BYTES]>> {
    let store = SecretStore::for_instance(data_dir, scratch);
    match store.read(KEY_ACCOUNT) {
        SecretRead::Found(encoded) => {
            let bytes = STANDARD.decode(encoded.trim()).ok()?;
            let raw = <[u8; KEY_BYTES]>::try_from(bytes.as_slice()).ok()?;
            Some(Zeroizing::new(raw))
        }
        SecretRead::Error => None,
        SecretRead::Missing => {
            let mut key = Zeroizing::new([0u8; KEY_BYTES]);
            if Backend::fill_random(&mut *key).is_err() {
                return None;
            }
            let encoded = Zeroizing::new(STANDARD.encode(*key));
            store.set(KEY_ACCOUNT, &encoded).then_some(key)
        }
    }
}

pub(super) fn replay_open_batch(
    worker: &FullTextWorker,
    days: u32,
    excluded: &[String],
    purges: Vec<DeferredPurge>,
    docs: Vec<OwnedIndexDocument>,
) {
    let _ = worker.prune_expired(days, ardia_state::store::now_ms());
    for site in excluded {
        let _ = worker.purge_site(site.clone());
    }
    replay_purges(worker, purges);
    for doc in docs {
        if ardia_browsing_core::history_index::is_url_indexable(&doc.url, false, excluded) {
            let _ = worker.try_index(doc);
        }
    }
}

pub(super) fn replay_purges(worker: &FullTextWorker, purges: Vec<DeferredPurge>) {
    for purge in purges {
        match purge {
            DeferredPurge::Urls { profile, urls } => {
                let _ = worker.purge_urls(profile, urls);
            }
            DeferredPurge::Range {
                profile,
                since_ms,
                until_ms,
            } => {
                let _ = worker.purge_range(profile, since_ms, until_ms);
            }
            DeferredPurge::Profile(profile) => {
                let _ = worker.purge_profile(profile);
            }
        }
    }
}

pub(super) fn finish_wipe_worker(mut worker: Arc<FullTextWorker>, data_dir: Option<&Path>) {
    for _ in 0..8 {
        match Arc::try_unwrap(worker) {
            Ok(owned) => {
                let _ = owned.wipe_and_stop();
                return;
            }
            Err(shared) => {
                worker = shared;
                std::thread::yield_now();
            }
        }
    }
    if let Some(dir) = data_dir {
        let _ = ardia_storage::full_text::FullTextStore::wipe(&db_path(dir));
    }
}

pub(super) const MAX_RAW_PAYLOAD_BYTES: usize = 256 * 1024;
const MAX_TITLE_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedPage {
    pub title: String,
    pub text: String,
}

pub fn parse_extracted_page(value: &Value) -> Option<ExtractedPage> {
    let raw = match value {
        Value::String(text) => {
            if text.len() > MAX_RAW_PAYLOAD_BYTES {
                return None;
            }
            serde_json::from_str::<Value>(text).ok()?
        }
        Value::Object(_) => value.clone(),
        _ => return None,
    };
    let object = raw.as_object()?;
    if object.get("skip").and_then(Value::as_bool) != Some(false) {
        return None;
    }
    let title: String = object
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect();
    let text_raw = object.get("text").and_then(Value::as_str)?;
    if text_raw.len() > MAX_RAW_PAYLOAD_BYTES {
        return None;
    }
    let text = clamp_indexed_text(text_raw);
    if text.is_empty() && title.trim().is_empty() {
        return None;
    }
    Some(ExtractedPage {
        title: title.trim().to_owned(),
        text,
    })
}

pub(super) fn filter_search_hits(
    host: Option<&HistoryIndexHost>,
    epoch: u64,
    retention_days: u32,
    excluded_before: &HashSet<String>,
    cutoff: i64,
    mut hits: Vec<ardia_browsing_core::history_index::FullTextHit>,
) -> Option<Vec<ardia_browsing_core::history_index::FullTextHit>> {
    if let Some(host) = host {
        if host.epoch != epoch
            || host.retention_days != retention_days
            || host.excluded_sites != *excluded_before
        {
            return None;
        }
        if !host.enabled {
            hits.clear();
        } else {
            let excluded: Vec<String> = host.excluded_sites.iter().cloned().collect();
            hits.retain(|hit| {
                hit.visited_ms >= cutoff
                    && (excluded.is_empty()
                        || ardia_browsing_core::history_index::is_url_indexable(
                            &hit.url, false, &excluded,
                        ))
            });
        }
    } else {
        hits.retain(|hit| hit.visited_ms >= cutoff);
    }
    Some(hits)
}
