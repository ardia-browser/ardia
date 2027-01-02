use browsing::history_index::{canonical_url, host_matches_domain, normalize_site, url_host};
use rusqlite::{TransactionBehavior, params};

use super::filter::may_contain;
use super::keys::{Head, Plain, SealedPart, Tag, build_aad};
use super::{FullTextStore, IndexPolicy};
use crate::error::Result;

const DELETE_BATCH: usize = 256;

impl FullTextStore {
    fn matching(
        &self,
        profile: Option<&Tag>,
        host: Option<&str>,
        wanted: impl Fn(&Head<'_>) -> bool,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Vec<i64>> {
        let probe = host.map(|host| self.keys.host_probe(host));
        let mut stmt = self.conn.prepare_cached(
            "SELECT doc_id, profile_tag, filter, url_tag, head FROM documents NOT INDEXED",
        )?;
        let mut rows = stmt.query([])?;
        let mut found = Vec::new();
        let mut plain = Plain::with_room(1024);
        while let Some(row) = rows.next()? {
            let owner: Tag = row.get(1)?;
            let filter = row.get_ref(2)?.as_blob().map_err(rusqlite::Error::from)?;
            if profile.is_some_and(|profile| *profile != owner)
                || probe.is_some_and(|probe| !may_contain(filter, probe))
            {
                continue;
            }
            if stopped() {
                break;
            }
            let url_tag: Tag = row.get(3)?;
            let aad = build_aad(&owner, &url_tag, SealedPart::Head);
            let sealed = row.get_ref(4)?.as_blob().map_err(rusqlite::Error::from)?;
            let drop = match self.keys.open(&aad, sealed, &mut plain) {
                Ok(head) => Head::decode(head).is_ok_and(|head| wanted(&head)),
                Err(_) => true,
            };
            if drop {
                found.push(row.get(0)?);
            }
        }
        Ok(found)
    }

    fn delete_documents(&mut self, ids: &[i64], stopped: &dyn Fn() -> bool) -> Result<usize> {
        let mut removed = 0;
        for batch in ids.chunks(DELETE_BATCH) {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            {
                let mut stmt = tx.prepare_cached("DELETE FROM documents WHERE doc_id = ?1")?;
                for id in batch {
                    removed += stmt.execute([id])?;
                }
            }
            tx.commit()?;
            if stopped() {
                break;
            }
        }
        Ok(removed)
    }

    pub fn purge_site(&mut self, profile: Option<&str>, domain: &str) -> Result<usize> {
        let Some(domain) = normalize_site(domain) else {
            return Ok(0);
        };
        let profile = profile.map(|profile| self.keys.profile(profile));
        let on_site = |head: &Head<'_>| {
            [Some(head.url), head.source]
                .into_iter()
                .flatten()
                .filter_map(url_host)
                .any(|host| host_matches_domain(&host, &domain))
        };
        let ids = self.matching(profile.as_ref(), Some(&domain), on_site, &|| false)?;
        self.delete_documents(&ids, &|| false)
    }

    pub fn purge_urls(&mut self, profile: &str, urls: &[String], since_ms: i64) -> Result<usize> {
        let profile = self.keys.profile(profile);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut removed = 0;
        {
            let mut pages =
                tx.prepare_cached("DELETE FROM documents WHERE profile_tag = ?1 AND url_tag = ?2 AND visited_ms >= ?3")?;
            let mut items = tx.prepare_cached(
                "DELETE FROM documents WHERE source_tag = ?2 AND profile_tag = ?1 AND visited_ms >= ?3",
            )?;
            for url in urls {
                let url = self.keys.url(canonical_url(url));
                let owned = params![profile.as_slice(), url.as_slice(), since_ms];
                removed += pages.execute(owned)? + items.execute(owned)?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn purge_range(
        &mut self,
        profile: Option<&str>,
        since_ms: Option<i64>,
        until_ms: i64,
    ) -> Result<usize> {
        let profile = profile.map(|profile| self.keys.profile(profile));
        let (since, until) = since_ms.map_or((i64::MIN, i64::MAX), |since| (since, until_ms));
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE visited_ms BETWEEN ?1 AND ?2 AND (?3 IS NULL OR profile_tag = ?3)",
            params![since, until, profile.as_ref().map(Tag::as_slice)],
        )?)
    }

    pub fn purge_profile(&mut self, profile: &str) -> Result<usize> {
        let profile = self.keys.profile(profile);
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE profile_tag = ?1",
            [profile.as_slice()],
        )?)
    }

    pub fn prune_expired(&mut self, policy: &IndexPolicy, now_ms: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM documents WHERE visited_ms < ?1",
            [policy.cutoff_ms(now_ms)],
        )?)
    }

    pub fn enforce(
        &mut self,
        policy: &IndexPolicy,
        now_ms: i64,
        stopped: &dyn Fn() -> bool,
    ) -> Result<usize> {
        let expired = self.prune_expired(policy, now_ms)?;
        if policy.rules.is_empty() {
            return Ok(expired);
        }
        let refused = |head: &Head<'_>| !policy.admits(head.url, head.source);
        let ids = self.matching(None, None, refused, stopped)?;
        Ok(expired + self.delete_documents(&ids, stopped)?)
    }

    pub fn reclaim(&self) -> Result<()> {
        self.conn
            .prepare("PRAGMA incremental_vacuum")?
            .query([])
            .and_then(|mut rows| {
                while rows.next()?.is_some() {}
                Ok(())
            })?;
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }
}
