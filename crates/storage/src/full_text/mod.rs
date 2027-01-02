use std::path::{Path, PathBuf};
use std::sync::Arc;

use browsing::history::stored_title;
use browsing::history_index::{
    DEFAULT_RETENTION_DAYS, IndexRules, IndexStats, MAX_KEYS_PER_DOC, PageText, PageView,
    canonical_url, expiry_cutoff_ms, is_url_indexable, url_host, with_index_keys,
};
use crypto::{Backend, Crypto, KEY_BYTES};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use zeroize::Zeroizing;

use crate::error::{Result, StorageError};
use crate::schema;

pub mod filter;
mod inbox;
pub mod keys;
mod purge;
mod search;
mod worker;
use filter::TokenFilter;
use keys::{DerivedKeys, Head, Plain, SealedPart, TAG_BYTES, Tag, build_aad};
mod fence;
mod queue;
pub use fence::{Deletions, PurgeFence, Unchanged};
pub use queue::{BoundedQueue, DEFAULT_QUEUE_CAPACITY, OwnedIndexDocument, Purge};
pub use worker::{
    Change, Clock, FullTextWorker, Reply, SearchRequest, Watcher, cleanup_wait, next_cleanup,
};

pub const FULL_TEXT_SCHEMA_VERSION: i64 = 2;
const SALT_BYTES: usize = 32;
const KEY_CHECK_AAD: &[u8] = b"meta:check";
const KEY_CHECK_SENTINEL: &[u8] = b"ardia.history-index.v2";
const PAGE_BYTES: i64 = 16 * 1024;
const CACHE_KIB: i64 = 8 * 1024;
const WAL_LIMIT_BYTES: i64 = 8 * 1024 * 1024;

const FULL_TEXT_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS documents (
    doc_id INTEGER PRIMARY KEY,
    visited_ms INTEGER NOT NULL,
    profile_tag BLOB NOT NULL,
    filter BLOB NOT NULL,
    url_tag BLOB NOT NULL,
    source_tag BLOB,
    content_hash BLOB NOT NULL,
    head BLOB NOT NULL,
    UNIQUE(profile_tag, url_tag)
);
CREATE INDEX IF NOT EXISTS documents_visited ON documents(visited_ms);
CREATE INDEX IF NOT EXISTS documents_source ON documents(source_tag) WHERE source_tag IS NOT NULL;
CREATE TABLE IF NOT EXISTS bodies (
    doc_id INTEGER PRIMARY KEY REFERENCES documents(doc_id) ON DELETE CASCADE,
    sealed BLOB NOT NULL
);
"#;

#[derive(Clone, Debug)]
pub struct IndexPolicy {
    pub retention_days: u32,
    pub rules: Arc<IndexRules>,
}

impl Default for IndexPolicy {
    fn default() -> Self {
        Self {
            retention_days: DEFAULT_RETENTION_DAYS,
            rules: Arc::default(),
        }
    }
}

impl IndexPolicy {
    #[must_use]
    pub fn cutoff_ms(&self, now_ms: i64) -> i64 {
        expiry_cutoff_ms(now_ms, self.retention_days)
    }

    #[must_use]
    pub fn admits(&self, url: &str, source: Option<&str>) -> bool {
        is_url_indexable(url, false, &self.rules)
            && source.is_none_or(|source| is_url_indexable(source, false, &self.rules))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct IndexDocument<'a> {
    pub profile: &'a str,
    pub url: &'a str,
    pub source: Option<&'a str>,
    pub title: &'a str,
    pub text: &'a PageText,
    pub visited_ms: i64,
    pub keep_earlier: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpsertOutcome {
    Indexed,
    Deduplicated,
    Skipped,
}

pub struct FullTextStore {
    conn: Connection,
    keys: DerivedKeys,
}

fn pragma_i64(conn: &Connection, name: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?)
}

fn read_meta(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

impl FullTextStore {
    pub fn open(path: &Path, master_key: &[u8; KEY_BYTES]) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::io(parent, e))?;
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut conn = Connection::open_with_flags(path, flags)?;
        conn.pragma_update(None, "page_size", PAGE_BYTES)?;
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        schema::configure(&conn)?;
        conn.pragma_update(None, "cache_size", -CACHE_KIB)?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.pragma_update(None, "journal_size_limit", WAL_LIMIT_BYTES)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(FULL_TEXT_SCHEMA)?;
        let keys = match read_meta(&tx, "salt")? {
            Some(salt) => Self::unlock(&tx, master_key, &salt)?,
            None => Self::initialize(&tx, master_key)?,
        };
        tx.commit()?;
        Ok(Self { conn, keys })
    }

    pub fn open_reader(path: &Path, master_key: &[u8; KEY_BYTES]) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.pragma_update(None, "query_only", "ON")?;
        conn.pragma_update(None, "cache_size", -CACHE_KIB)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let salt = read_meta(&conn, "salt")?.ok_or(StorageError::Crypto)?;
        let keys = Self::unlock(&conn, master_key, &salt)?;
        Ok(Self { conn, keys })
    }

    fn unlock(conn: &Connection, master_key: &[u8; KEY_BYTES], salt: &[u8]) -> Result<DerivedKeys> {
        if salt.len() != SALT_BYTES
            || read_meta(conn, "version")?.as_deref()
                != Some(FULL_TEXT_SCHEMA_VERSION.to_le_bytes().as_slice())
        {
            return Err(StorageError::Crypto);
        }
        let keys = DerivedKeys::derive(master_key, salt)?;
        let check = read_meta(conn, "key_check")?.ok_or(StorageError::Crypto)?;
        let mut plain = Plain::with_room(check.len());
        if keys.open(KEY_CHECK_AAD, &check, &mut plain)? != KEY_CHECK_SENTINEL {
            return Err(StorageError::Crypto);
        }
        Ok(keys)
    }

    fn initialize(conn: &Connection, master_key: &[u8; KEY_BYTES]) -> Result<DerivedKeys> {
        let mut salt = [0u8; SALT_BYTES];
        Backend::fill_random(&mut salt).map_err(|_| StorageError::Crypto)?;
        let keys = DerivedKeys::derive(master_key, &salt)?;
        let check = keys.seal(KEY_CHECK_AAD, KEY_CHECK_SENTINEL)?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('version', ?1), ('salt', ?2), ('key_check', ?3)",
            params![
                FULL_TEXT_SCHEMA_VERSION.to_le_bytes().as_slice(),
                salt.as_slice(),
                check
            ],
        )?;
        Ok(keys)
    }

    pub fn upsert(
        &mut self,
        doc: &IndexDocument<'_>,
        policy: &IndexPolicy,
        now_ms: i64,
    ) -> Result<UpsertOutcome> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let outcome = upsert_in(&tx, &self.keys, doc, policy, now_ms)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub(super) fn upsert_all<'a>(
        &mut self,
        docs: impl Iterator<Item = IndexDocument<'a>>,
        policy: &IndexPolicy,
        now_ms: i64,
    ) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for doc in docs {
            upsert_in(&tx, &self.keys, &doc, policy, now_ms)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn document_count(&self) -> Result<usize> {
        Ok(usize::try_from(self.stats()?.pages).unwrap_or(usize::MAX))
    }

    pub fn stats(&self) -> Result<IndexStats> {
        let pages: i64 = self
            .conn
            .prepare_cached("SELECT COUNT(*) FROM documents")?
            .query_row([], |row| row.get(0))?;
        let used =
            pragma_i64(&self.conn, "page_count")? - pragma_i64(&self.conn, "freelist_count")?;
        let bytes = used.saturating_mul(pragma_i64(&self.conn, "page_size")?);
        Ok(IndexStats {
            pages: u64::try_from(pages).unwrap_or(0),
            bytes: u64::try_from(bytes).unwrap_or(0),
        })
    }

    pub(super) fn interrupt_handle(&self) -> rusqlite::InterruptHandle {
        self.conn.get_interrupt_handle()
    }

    pub fn oldest_visit(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .prepare_cached("SELECT MIN(visited_ms) FROM documents")?
            .query_row([], |row| row.get(0))?)
    }

    pub fn wipe(path: &Path) -> Result<()> {
        for suffix in ["", "-wal", "-shm"] {
            let mut os = path.as_os_str().to_os_string();
            os.push(suffix);
            let target = PathBuf::from(os);
            if let Err(err) = std::fs::remove_file(&target)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(StorageError::io(target, err));
            }
        }
        Ok(())
    }
}

struct Saved {
    doc_id: i64,
    content_hash: Vec<u8>,
    visited: bool,
}

fn saved_document(conn: &Connection, profile: &Tag, url: &Tag) -> Result<Option<Saved>> {
    Ok(conn
        .prepare_cached(
            "SELECT doc_id, content_hash, source_tag IS NULL FROM documents WHERE profile_tag = ?1 AND url_tag = ?2",
        )?
        .query_row(params![profile.as_slice(), url.as_slice()], |row| {
            Ok(Saved {
                doc_id: row.get(0)?,
                content_hash: row.get(1)?,
                visited: row.get(2)?,
            })
        })
        .optional()?)
}

pub(super) fn read_body<'a>(
    conn: &Connection,
    keys: &DerivedKeys,
    aad: &[u8],
    doc_id: i64,
    plain: &'a mut Plain,
) -> Result<Option<&'a [u8]>> {
    let mut stmt = conn.prepare_cached("SELECT sealed FROM bodies WHERE doc_id = ?1")?;
    let mut rows = stmt.query([doc_id])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let sealed = row.get_ref(0)?.as_blob().map_err(rusqlite::Error::from)?;
    keys.open(aad, sealed, plain).map(Some)
}

fn upsert_in(
    conn: &Connection,
    keys: &DerivedKeys,
    doc: &IndexDocument<'_>,
    policy: &IndexPolicy,
    now_ms: i64,
) -> Result<UpsertOutcome> {
    let url = canonical_url(doc.url);
    let source = doc
        .source
        .map(canonical_url)
        .filter(|source| *source != url);
    let title = stored_title(doc.title);
    let title = title.as_str();
    if (doc.text.is_empty() && title.is_empty())
        || doc.visited_ms < policy.cutoff_ms(now_ms)
        || !policy.admits(url, source)
    {
        return Ok(UpsertOutcome::Skipped);
    }
    let (profile_tag, url_tag) = (keys.profile(doc.profile), keys.url(url));
    let saved = saved_document(conn, &profile_tag, &url_tag)?;
    if source.is_some() && saved.as_ref().is_some_and(|saved| saved.visited) {
        return Ok(UpsertOutcome::Skipped);
    }
    let body_aad = build_aad(&profile_tag, &url_tag, SealedPart::Body);
    let mut merged = None;
    let mut plain = Plain::with_room(0);
    if doc.keep_earlier
        && let Some(saved) = &saved
        && let Some(earlier) = read_body(conn, keys, &body_aad, saved.doc_id, &mut plain)?
    {
        let mut text = doc.text.clone();
        text.keep_earlier(&PageView::decode(earlier).ok_or(StorageError::Crypto)?);
        merged = Some(text);
    }
    let text = merged.as_ref().unwrap_or(doc.text);
    let head = Head { url, source, title }.encode();
    let mut body = Zeroizing::new(Vec::new());
    text.encode(&mut body);
    let content_hash = keys.content(&head, &body);
    if let Some(saved) = &saved
        && saved.content_hash == content_hash
    {
        conn.prepare_cached(
            "UPDATE documents SET visited_ms = ?1 WHERE doc_id = ?2 AND visited_ms < ?1",
        )?
        .execute(params![doc.visited_ms, saved.doc_id])?;
        return Ok(UpsertOutcome::Deduplicated);
    }
    let filter = filter_for(keys, url, source, title, text.text());
    let source_tag = source.map(|source| keys.url(source));
    let head = keys.seal(&build_aad(&profile_tag, &url_tag, SealedPart::Head), &head)?;
    let doc_id: i64 = conn
        .prepare_cached(
            "INSERT INTO documents (visited_ms, profile_tag, filter, url_tag, source_tag, content_hash, head) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(profile_tag, url_tag) DO UPDATE SET visited_ms = MAX(visited_ms, excluded.visited_ms), filter = excluded.filter, source_tag = excluded.source_tag, content_hash = excluded.content_hash, head = excluded.head
             RETURNING doc_id",
        )?
        .query_row(
            params![
                doc.visited_ms,
                profile_tag.as_slice(),
                filter.bytes(),
                url_tag.as_slice(),
                source_tag.as_ref().map(<[u8; TAG_BYTES]>::as_slice),
                content_hash.as_slice(),
                head
            ],
            |row| row.get(0),
        )?;
    conn.prepare_cached(
        "INSERT INTO bodies (doc_id, sealed) VALUES (?1, ?2) ON CONFLICT(doc_id) DO UPDATE SET sealed = excluded.sealed",
    )?
    .execute(params![doc_id, keys.seal(&body_aad, &body)?])?;
    Ok(UpsertOutcome::Indexed)
}

fn filter_for(
    keys: &DerivedKeys,
    url: &str,
    source: Option<&str>,
    title: &str,
    text: &str,
) -> TokenFilter {
    let mut probes = Vec::new();
    for page in [Some(url), source].into_iter().flatten() {
        if let Some(host) = url_host(page) {
            keys.host_probes(&host, |probe| probes.push(probe));
        }
    }
    let complete = with_index_keys(title, text, |index_keys| {
        probes.extend(index_keys.iter().map(|key| keys.key_probe(*key)));
        index_keys.len() < MAX_KEYS_PER_DOC
    });
    if !complete {
        return TokenFilter::matching_everything();
    }
    let mut filter = TokenFilter::for_keys(probes.len());
    for probe in probes {
        filter.insert(probe);
    }
    filter
}
