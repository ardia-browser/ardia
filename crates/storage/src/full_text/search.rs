use std::collections::HashSet;

use browsing::history_index::{
    FullTextHit, HitKind, MAX_INDEXED_TEXT_BYTES, MAX_SNIPPET_CHARS, MatchedPart, PageView,
    ParsedQuery, QueryScope, canonical_url, extract_snippet, host_matches_domain, url_host,
};
use rusqlite::params;

use super::filter::{Probe, may_contain};
use super::keys::{Head, Plain, SealedPart, Tag, build_aad};
use super::{FullTextStore, IndexPolicy, read_body};
use crate::error::{Result, StorageError};

const HEAD_ROOM: usize = 1024;
const BODY_ROOM: usize = MAX_INDEXED_TEXT_BYTES / 4;
const LINKS_PER_PAGE: usize = 3;
const CANCEL_CHECK_ROWS: usize = 256;

struct Candidate {
    visited_ms: i64,
    doc_id: i64,
}

impl FullTextStore {
    pub fn search(
        &self,
        profile: &str,
        query: &ParsedQuery,
        limit: usize,
        policy: &IndexPolicy,
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<FullTextHit>> {
        if limit == 0 || (query.terms.is_empty() && query.scope == QueryScope::Global) {
            return Ok(Vec::new());
        }
        let profile_tag = self.keys.profile(profile);
        let mut probes = self.keys.term_probes(&query.terms);
        if let QueryScope::Site(site) = &query.scope {
            probes.push(self.keys.host_probe(site));
        }
        let cutoff = policy.cutoff_ms(now_ms);
        let mut candidates = self.candidates(&profile_tag, query, &probes, cutoff, cancelled)?;
        candidates.sort_unstable_by_key(|c| std::cmp::Reverse((c.visited_ms, c.doc_id)));
        let mut hits = Vec::new();
        let mut shown = HashSet::new();
        let mut plain = [Plain::with_room(HEAD_ROOM), Plain::with_room(BODY_ROOM)];
        for candidate in candidates {
            if hits.len() >= limit || cancelled() {
                break;
            }
            self.read_hits(&profile_tag, query, policy, &candidate, &mut plain, |hit| {
                if hits.len() < limit && shown.insert(hit.url.clone()) {
                    hits.push(hit);
                }
            })?;
        }
        Ok(hits)
    }

    fn candidates(
        &self,
        profile: &Tag,
        query: &ParsedQuery,
        probes: &[Probe],
        cutoff: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Candidate>> {
        let mut found = Vec::new();
        let mut keep = |row: &rusqlite::Row<'_>| -> Result<()> {
            let filter = row.get_ref(2)?.as_blob().map_err(rusqlite::Error::from)?;
            if probes.iter().all(|probe| may_contain(filter, *probe)) {
                found.push(Candidate {
                    doc_id: row.get(0)?,
                    visited_ms: row.get(1)?,
                });
            }
            Ok(())
        };
        let mut read = 0usize;
        let mut take = |mut rows: rusqlite::Rows<'_>| -> Result<()> {
            while let Some(row) = rows.next()? {
                if read.is_multiple_of(CANCEL_CHECK_ROWS) && cancelled() {
                    return Ok(());
                }
                read += 1;
                keep(row)?;
            }
            Ok(())
        };
        if let QueryScope::Url(url) = &query.scope {
            let url = self.keys.url(canonical_url(url));
            let mut stmt = self.conn.prepare_cached(
                "SELECT doc_id, visited_ms, filter FROM documents WHERE profile_tag = ?1 AND url_tag = ?2 AND visited_ms >= ?3
                 UNION ALL
                 SELECT doc_id, visited_ms, filter FROM documents WHERE source_tag = ?2 AND profile_tag = ?1 AND visited_ms >= ?3",
            )?;
            take(stmt.query(params![profile.as_slice(), url.as_slice(), cutoff])?)?;
        } else {
            let mut stmt = self.conn.prepare_cached(
                "SELECT doc_id, visited_ms, filter FROM documents NOT INDEXED WHERE profile_tag = ?1 AND visited_ms >= ?2",
            )?;
            take(stmt.query(params![profile.as_slice(), cutoff])?)?;
        }
        Ok(found)
    }

    fn read_hits(
        &self,
        profile: &Tag,
        query: &ParsedQuery,
        policy: &IndexPolicy,
        candidate: &Candidate,
        [head_plain, body_plain]: &mut [Plain; 2],
        mut each: impl FnMut(FullTextHit),
    ) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT url_tag, head FROM documents WHERE doc_id = ?1")?;
        let mut rows = stmt.query([candidate.doc_id])?;
        let Some(row) = rows.next()? else {
            return Ok(());
        };
        let url_tag: Tag = row.get(0)?;
        let sealed = row.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
        let aad = build_aad(profile, &url_tag, SealedPart::Head);
        let Some(head) = readable(self.keys.open(&aad, sealed, head_plain))? else {
            return Ok(());
        };
        let head = Head::decode(head)?;
        if !policy.admits(head.url, head.source) || !in_scope(&head, &query.scope) {
            return Ok(());
        }
        let aad = build_aad(profile, &url_tag, SealedPart::Body);
        let body = read_body(&self.conn, &self.keys, &aad, candidate.doc_id, body_plain);
        let Some(body) = readable(body)?.flatten() else {
            return Ok(());
        };
        let page = PageView::decode(body).ok_or(StorageError::Crypto)?;
        for part in page.matched(head.title, &query.terms, LINKS_PER_PAGE) {
            each(match part {
                MatchedPart::Link { text, href } if policy.admits(href, None) => FullTextHit {
                    kind: HitKind::Link,
                    url: href.to_owned(),
                    title: text.chars().take(MAX_SNIPPET_CHARS).collect(),
                    visited_ms: candidate.visited_ms,
                    snippet: extract_snippet(text, &query.terms, MAX_SNIPPET_CHARS),
                    source_url: Some(head.url.to_owned()),
                },
                MatchedPart::Link { .. } | MatchedPart::Page => FullTextHit {
                    kind: if head.source.is_some() {
                        HitKind::Post
                    } else {
                        HitKind::Page
                    },
                    url: head.url.to_owned(),
                    title: head.title.to_owned(),
                    visited_ms: candidate.visited_ms,
                    snippet: page_snippet(page.text, head.title, &query.terms),
                    source_url: head.source.map(str::to_owned),
                },
            });
        }
        Ok(())
    }
}

fn readable<T>(opened: Result<T>) -> Result<Option<T>> {
    match opened {
        Err(StorageError::Crypto) => Ok(None),
        opened => opened.map(Some),
    }
}

fn in_scope(head: &Head<'_>, scope: &QueryScope) -> bool {
    let QueryScope::Site(site) = scope else {
        return true;
    };
    [Some(head.url), head.source]
        .into_iter()
        .flatten()
        .filter_map(url_host)
        .any(|host| host_matches_domain(&host, site))
}

fn page_snippet(
    body: &str,
    title: &str,
    terms: &[String],
) -> Vec<browsing::history_index::SnippetPart> {
    let snippet = extract_snippet(body, terms, MAX_SNIPPET_CHARS);
    if terms.is_empty() || snippet.iter().any(|part| part.matched) {
        snippet
    } else {
        extract_snippet(title, terms, MAX_SNIPPET_CHARS)
    }
}
