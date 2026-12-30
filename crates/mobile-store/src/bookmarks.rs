use rusqlite::{Connection, Row, Transaction, params};

pub use browsing::bookmarks::{Bookmark, BookmarkError, BookmarkKind};
use browsing::bookmarks::{MOST_BOOKMARKS_PER_SPACE, clean_bookmark};

use crate::error::{StoreError, StoreResult};
use crate::rows::like_pattern;

fn from_row(row: &Row<'_>) -> rusqlite::Result<Bookmark> {
    let kind: String = row.get(3)?;
    let position: f64 = row.get(6)?;
    Ok(Bookmark {
        id: row.get(0)?,
        parent_id: row.get(1)?,
        space_id: row.get(2)?,
        kind: if kind == "folder" {
            BookmarkKind::Folder
        } else {
            BookmarkKind::Bookmark
        },
        title: row.get(4)?,
        url: row.get(5)?,
        position: if position.is_finite() { position } else { 0.0 },
        updated_ms: row.get(7)?,
    })
}

const COLUMNS: &str = "id, parent_id, space_id, kind, title, url, position, updated_ms";

pub fn replace_space(
    tx: &Transaction<'_>,
    space_id: Option<&str>,
    items: &[Bookmark],
) -> StoreResult<u64> {
    if items.len() > MOST_BOOKMARKS_PER_SPACE {
        return Err(StoreError::TooLarge {
            field: "bookmarks",
            limit: u64::try_from(MOST_BOOKMARKS_PER_SPACE).unwrap_or(u64::MAX),
        });
    }
    tx.execute(
        "UPDATE bookmarks SET parent_id = NULL WHERE parent_id IN \
         (SELECT id FROM bookmarks WHERE space_id IS ?1)",
        [space_id],
    )?;
    tx.execute("DELETE FROM bookmarks WHERE space_id IS ?1", [space_id])?;
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut insert = tx.prepare_cached(&format!(
        "INSERT INTO bookmarks ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT(id) DO NOTHING"
    ))?;
    let mut stored = 0u64;
    for item in items {
        let bookmark = match clean_bookmark(item) {
            Ok(bookmark) => bookmark,
            Err(BookmarkError::SelfParent) => {
                return Err(StoreError::Invalid("bookmark parent cycle"));
            }
            Err(_) => continue,
        };
        let inserted = insert.execute(params![
            bookmark.id,
            bookmark.parent_id,
            space_id,
            bookmark.kind.key(),
            bookmark.title,
            bookmark.url,
            bookmark.position,
            bookmark.updated_ms,
        ])?;
        if inserted == 0 {
            return Err(StoreError::Invalid("duplicate bookmark id"));
        }
        stored += 1;
    }
    tx.execute(
        "UPDATE bookmarks SET parent_id = NULL WHERE space_id IS ?1 AND parent_id IS NOT NULL \
         AND parent_id NOT IN (SELECT id FROM bookmarks WHERE space_id IS ?1 AND kind = 'folder')",
        [space_id],
    )?;
    let reachable: i64 = tx.query_row(
        "WITH RECURSIVE tree(id) AS (\
             SELECT id FROM bookmarks WHERE space_id IS ?1 AND parent_id IS NULL \
             UNION ALL \
             SELECT b.id FROM tree CROSS JOIN bookmarks b \
             WHERE b.space_id IS ?1 AND b.parent_id = tree.id\
         ) SELECT count(*) FROM tree",
        [space_id],
        |row| row.get(0),
    )?;
    if u64::try_from(reachable) != Ok(stored) {
        return Err(StoreError::Invalid("bookmark parent cycle"));
    }
    Ok(stored)
}

pub fn children(
    conn: &Connection,
    space_id: Option<&str>,
    parent_id: Option<&str>,
) -> StoreResult<Vec<Bookmark>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM bookmarks WHERE space_id IS ?1 AND parent_id IS ?2 ORDER BY position, id"
    ))?;
    let rows = statement.query_map(params![space_id, parent_id], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn search(conn: &Connection, text: &str, limit: u32) -> StoreResult<Vec<Bookmark>> {
    let pattern = like_pattern(text.trim());
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM bookmarks WHERE kind = 'bookmark' AND (title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\') \
         ORDER BY updated_ms DESC LIMIT ?2"
    ))?;
    let rows = statement.query_map(params![pattern, limit.min(1000)], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn all_urls(conn: &Connection, limit: u32) -> StoreResult<Vec<(String, String)>> {
    let mut statement = conn.prepare_cached(
        "SELECT url, title FROM bookmarks WHERE kind = 'bookmark' AND url IS NOT NULL ORDER BY updated_ms DESC LIMIT ?1",
    )?;
    let rows = statement.query_map(params![limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
