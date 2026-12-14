use rusqlite::{Connection, Row, Transaction, params};

use ardia_omnibox::safety::{clean_title, is_clean_url};

use crate::error::{StoreError, StoreResult};
use crate::history::keeps_url;

pub const MOST_READING_ITEMS: u32 = 5000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingItem {
    pub url: String,
    pub title: String,
    pub added_ms: i64,
    pub read_ms: Option<i64>,
}

const COLUMNS: &str = "url, title, added_ms, read_ms";

fn from_row(row: &Row<'_>) -> rusqlite::Result<ReadingItem> {
    Ok(ReadingItem {
        url: row.get(0)?,
        title: row.get(1)?,
        added_ms: row.get(2)?,
        read_ms: row.get(3)?,
    })
}

fn checked_url(url: &str) -> StoreResult<&str> {
    if keeps_url(url) && is_clean_url(url) {
        Ok(url)
    } else {
        Err(StoreError::Invalid("reading list url"))
    }
}

pub fn add(tx: &Transaction<'_>, url: &str, title: &str, now: i64) -> StoreResult<ReadingItem> {
    let item = ReadingItem {
        url: checked_url(url)?.to_owned(),
        title: clean_title(title),
        added_ms: now,
        read_ms: None,
    };
    tx.prepare_cached(
        "INSERT INTO reading_list (url, title, added_ms, read_ms) VALUES (?1, ?2, ?3, NULL) \
         ON CONFLICT(url) DO UPDATE SET title = excluded.title, added_ms = excluded.added_ms, \
         read_ms = NULL",
    )?
    .execute(params![item.url, item.title, item.added_ms])?;
    tx.prepare_cached(
        "DELETE FROM reading_list WHERE url NOT IN \
         (SELECT url FROM reading_list ORDER BY added_ms DESC, url DESC LIMIT ?1)",
    )?
    .execute(params![MOST_READING_ITEMS])?;
    Ok(item)
}

pub fn list(conn: &Connection, unread_only: bool, limit: u32) -> StoreResult<Vec<ReadingItem>> {
    let filter = if unread_only {
        "WHERE read_ms IS NULL "
    } else {
        ""
    };
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM reading_list {filter}ORDER BY added_ms DESC, url DESC LIMIT ?1"
    ))?;
    let rows = statement.query_map(params![limit.min(MOST_READING_ITEMS)], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn mark_read(tx: &Transaction<'_>, url: &str, read: bool, now: i64) -> StoreResult<bool> {
    let read_ms = read.then_some(now);
    let changed = tx
        .prepare_cached("UPDATE reading_list SET read_ms = ?2 WHERE url = ?1")?
        .execute(params![checked_url(url)?, read_ms])?;
    Ok(changed > 0)
}

pub fn remove(tx: &Transaction<'_>, urls: &[String]) -> StoreResult<u64> {
    let mut removed = 0u64;
    for url in urls {
        let changed = tx
            .prepare_cached("DELETE FROM reading_list WHERE url = ?1")?
            .execute(params![url])?;
        removed = removed.saturating_add(u64::try_from(changed).unwrap_or(0));
    }
    Ok(removed)
}
