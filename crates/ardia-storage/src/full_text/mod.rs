use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ardia_browsing_core::history_index::{
    FullTextHit, MAX_SNIPPET_CHARS, ParsedQuery, QueryScope, canonical_url, clamp_indexed_text,
    extract_snippet, host_suffixes, index_keys_for_text, normalize_excluded_site, query_lookup_key,
    retention_cutoff_ms, text_matches_terms, url_host,
};
use ardia_crypto::{Backend, Crypto, KEY_BYTES, NONCE_BYTES};
use rusqlite::types::Value as SqlValue;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, TransactionBehavior, params, params_from_iter,
};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::error::{Result, StorageError};
use crate::schema;

mod worker;
pub use worker::{BoundedQueue, DEFAULT_QUEUE_CAPACITY, FullTextWorker, OwnedIndexDocument};

pub const FULL_TEXT_SCHEMA_VERSION: i64 = 1;
const TAG_BYTES: usize = 16;
const SALT_BYTES: usize = 32;
const CANDIDATE_LIMIT: i64 = 128;
const ENVELOPE_VERSION: u8 = 1;
const KEY_CHECK_SENTINEL: &[u8] = b"ardia.history-index.v1";

const FULL_TEXT_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS documents (
    doc_id INTEGER PRIMARY KEY,
    profile_tag BLOB NOT NULL,
    url_tag BLOB NOT NULL,
    content_hash BLOB NOT NULL,
    visited_ms INTEGER NOT NULL,
    nonce BLOB NOT NULL,
    ciphertext BLOB NOT NULL,
    UNIQUE(profile_tag, url_tag)
);
CREATE INDEX IF NOT EXISTS documents_visited ON documents(visited_ms);
CREATE INDEX IF NOT EXISTS documents_profile_visited ON documents(profile_tag, visited_ms DESC);
CREATE TABLE IF NOT EXISTS doc_hosts (
    profile_tag BLOB NOT NULL,
    host_tag BLOB NOT NULL,
    doc_id INTEGER NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
    PRIMARY KEY (profile_tag, host_tag, doc_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS doc_hosts_doc ON doc_hosts(doc_id);
CREATE TABLE IF NOT EXISTS postings (
    profile_tag BLOB NOT NULL,
    token_tag BLOB NOT NULL,
    doc_id INTEGER NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
    PRIMARY KEY (profile_tag, token_tag, doc_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS postings_doc ON postings(doc_id);
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexDocument<'a> {
    pub profile: &'a str,
    pub url: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub visited_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpsertOutcome {
    Indexed,
    Deduplicated,
    Skipped,
}

struct DerivedKeys {
    enc: Zeroizing<[u8; KEY_BYTES]>,
    tok: Zeroizing<[u8; KEY_BYTES]>,
}

impl DerivedKeys {
    fn derive(master: &[u8; KEY_BYTES], salt: &[u8]) -> Result<Self> {
        let mut enc = Zeroizing::new([0u8; KEY_BYTES]);
        let mut tok = Zeroizing::new([0u8; KEY_BYTES]);
        Backend::hkdf_sha256(master, salt, b"ardia.history-index.enc.v1", &mut *enc)
            .map_err(|_| StorageError::Crypto)?;
        Backend::hkdf_sha256(master, salt, b"ardia.history-index.tok.v1", &mut *tok)
            .map_err(|_| StorageError::Crypto)?;
        Ok(Self { enc, tok })
    }

    fn tag(&self, domain: &[u8], value: &[u8]) -> [u8; TAG_BYTES] {
        let mac = Backend::hmac_sha256(&*self.tok, &[domain, value]);
        let mut out = [0u8; TAG_BYTES];
        out.copy_from_slice(&mac[..TAG_BYTES]);
        out
    }

    fn content_hash(&self, title: &str, body: &str) -> [u8; 32] {
        let body_digest = Backend::sha256(body.as_bytes());
        Backend::hmac_sha256(&*self.tok, &[b"h:", title.as_bytes(), b"\0", &body_digest])
    }
}

pub fn build_aad(
    profile_tag: &[u8; TAG_BYTES],
    url_tag: &[u8; TAG_BYTES],
) -> [u8; 1 + TAG_BYTES * 2] {
    let mut aad = [0u8; 1 + TAG_BYTES * 2];
    aad[0] = ENVELOPE_VERSION;
    aad[1..1 + TAG_BYTES].copy_from_slice(profile_tag);
    aad[1 + TAG_BYTES..].copy_from_slice(url_tag);
    aad
}

fn seal_bytes(
    key: &[u8; KEY_BYTES],
    aad: &[u8],
    plain: &[u8],
) -> Result<([u8; NONCE_BYTES], Vec<u8>)> {
    let mut nonce = [0u8; NONCE_BYTES];
    Backend::fill_random(&mut nonce).map_err(|_| StorageError::Crypto)?;
    let sealed =
        Backend::aes256gcm_seal(key, &nonce, aad, plain).map_err(|_| StorageError::Crypto)?;
    Ok((nonce, sealed))
}

fn open_bytes(
    key: &[u8; KEY_BYTES],
    nonce: &[u8],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let nonce: [u8; NONCE_BYTES] = nonce.try_into().map_err(|_| StorageError::Crypto)?;
    Backend::aes256gcm_open(key, &nonce, aad, sealed).map_err(|_| StorageError::Crypto)
}

pub struct FullTextStore {
    conn: Connection,
    keys: DerivedKeys,
}

impl FullTextStore {
    pub fn open(path: &Path, master_key: &[u8; KEY_BYTES]) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::io(parent, e))?;
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        schema::configure(&conn)?;
        conn.execute_batch(FULL_TEXT_SCHEMA)?;
        let existing_salt: Option<Vec<u8>> = conn
            .query_row("SELECT value FROM meta WHERE key = 'salt'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let keys = match existing_salt {
            Some(salt) if salt.len() == SALT_BYTES => {
                let keys = DerivedKeys::derive(master_key, &salt)?;
                let check: Vec<u8> = conn
                    .query_row(
                        "SELECT value FROM meta WHERE key = 'key_check'",
                        [],
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or(StorageError::Crypto)?;
                if check.len() <= NONCE_BYTES {
                    return Err(StorageError::Crypto);
                }
                let plain = open_bytes(
                    &keys.enc,
                    &check[..NONCE_BYTES],
                    b"meta:check",
                    &check[NONCE_BYTES..],
                )?;
                if plain.as_slice() != KEY_CHECK_SENTINEL {
                    return Err(StorageError::Crypto);
                }
                keys
            }
            Some(_) => return Err(StorageError::Crypto),
            None => {
                let mut salt = [0u8; SALT_BYTES];
                Backend::fill_random(&mut salt).map_err(|_| StorageError::Crypto)?;
                let keys = DerivedKeys::derive(master_key, &salt)?;
                let (nonce, sealed) = seal_bytes(&keys.enc, b"meta:check", KEY_CHECK_SENTINEL)?;
                let mut check = Vec::with_capacity(NONCE_BYTES + sealed.len());
                check.extend_from_slice(&nonce);
                check.extend_from_slice(&sealed);
                conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('version', ?1), ('salt', ?2), ('key_check', ?3)",
                    params![
                        FULL_TEXT_SCHEMA_VERSION.to_le_bytes().as_slice(),
                        salt.as_slice(),
                        check.as_slice()
                    ],
                )?;
                keys
            }
        };
        Ok(Self { conn, keys })
    }

    pub fn upsert(
        &mut self,
        doc: &IndexDocument<'_>,
        retention_days: u32,
        now_ms: i64,
    ) -> Result<UpsertOutcome> {
        let clean_url = canonical_url(doc.url);
        let Some(host) = url_host(clean_url) else {
            return Ok(UpsertOutcome::Skipped);
        };
        let body = clamp_indexed_text(doc.body);
        let title = doc.title.trim();
        if body.is_empty() && title.is_empty() {
            return Ok(UpsertOutcome::Skipped);
        }
        let cutoff = retention_cutoff_ms(now_ms, retention_days);
        if doc.visited_ms < cutoff {
            return Ok(UpsertOutcome::Skipped);
        }
        let profile_tag = self.keys.tag(b"p:", doc.profile.as_bytes());
        let url_tag = self.keys.tag(b"u:", clean_url.as_bytes());
        let content_hash = self.keys.content_hash(title, &body);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(i64, Vec<u8>)> = tx
            .query_row(
                "SELECT doc_id, content_hash FROM documents WHERE profile_tag = ?1 AND url_tag = ?2",
                params![profile_tag.as_slice(), url_tag.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let outcome = if let Some((doc_id, saved_hash)) = &existing
            && saved_hash.as_slice() == content_hash.as_slice()
        {
            tx.execute(
                "UPDATE documents SET visited_ms = MAX(visited_ms, ?1) WHERE doc_id = ?2",
                params![doc.visited_ms, doc_id],
            )?;
            UpsertOutcome::Deduplicated
        } else {
            let plain = Zeroizing::new(
                serde_json::to_vec(&json!({ "u": clean_url, "t": title, "b": body }))
                    .map_err(|_| StorageError::Crypto)?,
            );
            let aad = build_aad(&profile_tag, &url_tag);
            let (nonce, sealed) = seal_bytes(&self.keys.enc, &aad, &plain)?;
            let doc_id = if let Some((doc_id, _)) = existing {
                tx.execute(
                    "UPDATE documents SET content_hash = ?1, visited_ms = MAX(visited_ms, ?2), nonce = ?3, ciphertext = ?4 WHERE doc_id = ?5",
                    params![
                        content_hash.as_slice(),
                        doc.visited_ms,
                        nonce.as_slice(),
                        sealed.as_slice(),
                        doc_id
                    ],
                )?;
                tx.execute("DELETE FROM postings WHERE doc_id = ?1", [doc_id])?;
                tx.execute("DELETE FROM doc_hosts WHERE doc_id = ?1", [doc_id])?;
                doc_id
            } else {
                tx.execute(
                    "INSERT INTO documents (profile_tag, url_tag, content_hash, visited_ms, nonce, ciphertext) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        profile_tag.as_slice(),
                        url_tag.as_slice(),
                        content_hash.as_slice(),
                        doc.visited_ms,
                        nonce.as_slice(),
                        sealed.as_slice()
                    ],
                )?;
                tx.last_insert_rowid()
            };
            {
                let mut host_stmt = tx.prepare_cached(
                    "INSERT OR IGNORE INTO doc_hosts (profile_tag, host_tag, doc_id) VALUES (?1, ?2, ?3)",
                )?;
                for suffix in host_suffixes(&host) {
                    let host_tag = self.keys.tag(b"h:", suffix.as_bytes());
                    host_stmt.execute(params![
                        profile_tag.as_slice(),
                        host_tag.as_slice(),
                        doc_id
                    ])?;
                }
            }
            {
                let mut tok_stmt = tx.prepare_cached(
                    "INSERT OR IGNORE INTO postings (profile_tag, token_tag, doc_id) VALUES (?1, ?2, ?3)",
                )?;
                for key in index_keys_for_text(title, &body) {
                    let tok_tag = self.keys.tag(b"t:", key.as_bytes());
                    tok_stmt.execute(params![
                        profile_tag.as_slice(),
                        tok_tag.as_slice(),
                        doc_id
                    ])?;
                }
            }
            UpsertOutcome::Indexed
        };
        tx.execute("DELETE FROM documents WHERE visited_ms < ?1", [cutoff])?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn search(
        &self,
        profile: &str,
        query: &ParsedQuery,
        limit: usize,
    ) -> Result<Vec<FullTextHit>> {
        if limit == 0 || (query.terms.is_empty() && matches!(query.scope, QueryScope::Global)) {
            return Ok(Vec::new());
        }
        let profile_tag = self.keys.tag(b"p:", profile.as_bytes());
        let mut token_tags: Vec<[u8; TAG_BYTES]> = Vec::new();
        for term in &query.terms {
            if let Some(key) = query_lookup_key(term) {
                let tag = self.keys.tag(b"t:", key.as_bytes());
                if !token_tags.contains(&tag) {
                    token_tags.push(tag);
                }
            }
        }
        let mut sql =
            String::from("SELECT d.doc_id, d.url_tag, d.visited_ms, d.nonce, d.ciphertext FROM ");
        let mut base_args: Vec<SqlValue> = Vec::new();
        let mut conds: Vec<String> = Vec::new();
        let mut push_blob = |bytes: &[u8]| -> usize {
            base_args.push(SqlValue::Blob(bytes.to_vec()));
            base_args.len()
        };
        let p_idx = push_blob(&profile_tag);
        match &query.scope {
            QueryScope::Site(site) => {
                let Some(norm) = normalize_excluded_site(site) else {
                    return Ok(Vec::new());
                };
                let host_tag = self.keys.tag(b"h:", norm.as_bytes());
                let h_idx = push_blob(&host_tag);
                sql.push_str("doc_hosts h JOIN documents d ON d.doc_id = h.doc_id");
                conds.push(format!(
                    "h.profile_tag = ?{p_idx} AND h.host_tag = ?{h_idx}"
                ));
            }
            QueryScope::Url(url) => {
                let url_tag = self.keys.tag(b"u:", canonical_url(url).as_bytes());
                let u_idx = push_blob(&url_tag);
                sql.push_str("documents d");
                conds.push(format!("d.profile_tag = ?{p_idx} AND d.url_tag = ?{u_idx}"));
            }
            QueryScope::Global => {
                if let Some(first) = token_tags.first() {
                    let t_idx = push_blob(first);
                    sql.push_str("postings p0 JOIN documents d ON d.doc_id = p0.doc_id");
                    conds.push(format!(
                        "p0.profile_tag = ?{p_idx} AND p0.token_tag = ?{t_idx}"
                    ));
                } else {
                    sql.push_str("documents d");
                    conds.push(format!("d.profile_tag = ?{p_idx}"));
                }
            }
        }
        let skip = usize::from(matches!(query.scope, QueryScope::Global) && !token_tags.is_empty());
        for tag in token_tags.iter().skip(skip) {
            let t_idx = push_blob(tag);
            conds.push(format!(
                "EXISTS (SELECT 1 FROM postings p WHERE p.profile_tag = ?{p_idx} AND p.token_tag = ?{t_idx} AND p.doc_id = d.doc_id)"
            ));
        }
        let cursor_ms_idx = base_args.len() + 1;
        let cursor_id_idx = base_args.len() + 2;
        let limit_idx = base_args.len() + 3;
        conds.push(format!(
            "(d.visited_ms < ?{cursor_ms_idx} OR (d.visited_ms = ?{cursor_ms_idx} AND d.doc_id < ?{cursor_id_idx}))"
        ));
        sql.push_str(" WHERE ");
        sql.push_str(&conds.join(" AND "));
        let _ = write!(
            sql,
            " ORDER BY d.visited_ms DESC, d.doc_id DESC LIMIT ?{limit_idx}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut hits = Vec::new();
        let mut cursor_ms = i64::MAX;
        let mut cursor_id = i64::MAX;
        loop {
            let mut args = base_args.clone();
            args.push(SqlValue::Integer(cursor_ms));
            args.push(SqlValue::Integer(cursor_id));
            args.push(SqlValue::Integer(CANDIDATE_LIMIT));
            let rows = stmt
                .query_map(params_from_iter(args.iter()), |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get::<_, Vec<u8>>(4)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let fetched = rows.len();
            for (doc_id, url_tag_vec, visited_ms, nonce, ciphertext) in rows {
                cursor_ms = visited_ms;
                cursor_id = doc_id;
                let url_tag: [u8; TAG_BYTES] =
                    url_tag_vec.try_into().map_err(|_| StorageError::Crypto)?;
                let aad = build_aad(&profile_tag, &url_tag);
                let plain = open_bytes(&self.keys.enc, &nonce, &aad, &ciphertext)?;
                let parsed: Value =
                    serde_json::from_slice(&plain).map_err(|_| StorageError::Crypto)?;
                let url = parsed
                    .get("u")
                    .and_then(Value::as_str)
                    .ok_or(StorageError::Crypto)?;
                let title = parsed.get("t").and_then(Value::as_str).unwrap_or_default();
                let body = parsed.get("b").and_then(Value::as_str).unwrap_or_default();
                if !text_matches_terms(title, body, &query.terms) {
                    continue;
                }
                let body_snippet = extract_snippet(body, &query.terms, MAX_SNIPPET_CHARS);
                let snippet = if body_snippet.iter().any(|p| p.matched) || query.terms.is_empty() {
                    body_snippet
                } else {
                    extract_snippet(title, &query.terms, MAX_SNIPPET_CHARS)
                };
                hits.push(FullTextHit {
                    url: url.to_owned(),
                    title: title.to_owned(),
                    visited_ms,
                    snippet,
                });
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
            if i64::try_from(fetched).unwrap_or(0) < CANDIDATE_LIMIT {
                break;
            }
        }
        Ok(hits)
    }

    pub fn purge_site(&mut self, profile: &str, domain: &str) -> Result<usize> {
        let Some(norm) = normalize_excluded_site(domain) else {
            return Ok(0);
        };
        let profile_tag = self.keys.tag(b"p:", profile.as_bytes());
        let host_tag = self.keys.tag(b"h:", norm.as_bytes());
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE doc_id IN (SELECT doc_id FROM doc_hosts WHERE profile_tag = ?1 AND host_tag = ?2)",
            params![profile_tag.as_slice(), host_tag.as_slice()],
        )?)
    }

    pub fn purge_site_all_profiles(&mut self, domain: &str) -> Result<usize> {
        let Some(norm) = normalize_excluded_site(domain) else {
            return Ok(0);
        };
        let host_tag = self.keys.tag(b"h:", norm.as_bytes());
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE doc_id IN (SELECT doc_id FROM doc_hosts WHERE host_tag = ?1)",
            [host_tag.as_slice()],
        )?)
    }

    pub fn purge_urls(&mut self, profile: &str, urls: &[String]) -> Result<usize> {
        let profile_tag = self.keys.tag(b"p:", profile.as_bytes());
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut removed = 0;
        {
            let mut stmt =
                tx.prepare_cached("DELETE FROM documents WHERE profile_tag = ?1 AND url_tag = ?2")?;
            for url in urls {
                let url_tag = self.keys.tag(b"u:", canonical_url(url).as_bytes());
                removed += stmt.execute(params![profile_tag.as_slice(), url_tag.as_slice()])?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn purge_range(
        &mut self,
        profile: &str,
        since_ms: Option<i64>,
        until_ms: i64,
    ) -> Result<usize> {
        let profile_tag = self.keys.tag(b"p:", profile.as_bytes());
        Ok(match since_ms {
            Some(since) => self.conn.execute(
                "DELETE FROM documents WHERE profile_tag = ?1 AND visited_ms >= ?2 AND visited_ms <= ?3",
                params![profile_tag.as_slice(), since, until_ms],
            )?,
            None => self.conn.execute(
                "DELETE FROM documents WHERE profile_tag = ?1",
                [profile_tag.as_slice()],
            )?,
        })
    }

    pub fn purge_profile(&mut self, profile: &str) -> Result<usize> {
        let profile_tag = self.keys.tag(b"p:", profile.as_bytes());
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE profile_tag = ?1",
            [profile_tag.as_slice()],
        )?)
    }

    pub fn prune_expired(&mut self, retention_days: u32, now_ms: i64) -> Result<usize> {
        let cutoff = retention_cutoff_ms(now_ms, retention_days);
        Ok(self
            .conn
            .execute("DELETE FROM documents WHERE visited_ms < ?1", [cutoff])?)
    }

    pub fn document_count(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM documents", [], |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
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
