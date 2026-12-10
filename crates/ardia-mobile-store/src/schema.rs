use rusqlite::{Connection, TransactionBehavior};

use crate::error::{StoreError, StoreResult};

pub const SCHEMA_VERSION: i64 = 2;

const MIGRATIONS: &[&[&str]] = &[
    &[
        "CREATE TABLE tabs (id TEXT PRIMARY KEY NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, \
     created_ms INTEGER NOT NULL, last_active_ms INTEGER NOT NULL, archived_at_ms INTEGER, \
     position REAL NOT NULL, space_id TEXT, favicon_url TEXT, theme_color TEXT, snapshot_file TEXT, \
     origin TEXT NOT NULL, received_key TEXT, received_from_device TEXT, pinned_key TEXT) STRICT",
        "CREATE INDEX tabs_archived_at ON tabs(archived_at_ms)",
        "CREATE INDEX tabs_received_key ON tabs(received_key) WHERE received_key IS NOT NULL",
        "CREATE TABLE tab_state (id TEXT PRIMARY KEY NOT NULL REFERENCES tabs(id) ON DELETE CASCADE, \
     data BLOB NOT NULL) STRICT",
        "CREATE TABLE visits (id INTEGER PRIMARY KEY NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, \
     visited_ms INTEGER NOT NULL, space_id TEXT, transition TEXT NOT NULL) STRICT",
        "CREATE INDEX visits_url ON visits(url)",
        "CREATE INDEX visits_visited ON visits(visited_ms, id)",
        "CREATE INDEX visits_space_visited ON visits(space_id, visited_ms)",
        "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) STRICT",
        "CREATE TABLE bookmarks (id TEXT PRIMARY KEY NOT NULL, \
     parent_id TEXT REFERENCES bookmarks(id) ON DELETE CASCADE, space_id TEXT, \
     kind TEXT NOT NULL CHECK (kind IN ('folder', 'bookmark')), title TEXT NOT NULL, url TEXT, \
     position REAL NOT NULL, updated_ms INTEGER NOT NULL) STRICT",
        "CREATE INDEX bookmarks_parent ON bookmarks(space_id, parent_id, position)",
        "CREATE TABLE downloads (id TEXT PRIMARY KEY NOT NULL, source_url TEXT NOT NULL, \
     file_name TEXT NOT NULL, mime_type TEXT, expected_bytes INTEGER, \
     received_bytes INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL, failure TEXT, \
     started_ms INTEGER NOT NULL, finished_ms INTEGER) STRICT",
        "CREATE INDEX downloads_started ON downloads(started_ms)",
        "CREATE TABLE outbox_applied (id TEXT PRIMARY KEY NOT NULL, applied_ms INTEGER NOT NULL) STRICT",
        "CREATE TABLE meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) STRICT",
    ],
    &[
        "CREATE INDEX visits_url_visited ON visits(url, visited_ms)",
        "DROP INDEX visits_url",
    ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Migrated {
    pub from: i64,
    pub to: i64,
}

pub fn user_version(conn: &Connection) -> StoreResult<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

pub fn migrate(conn: &mut Connection) -> StoreResult<Migrated> {
    let from = user_version(conn)?;
    if from > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema {
            found: from,
            supported: SCHEMA_VERSION,
        });
    }
    if from == SCHEMA_VERSION {
        return Ok(Migrated { from, to: from });
    }
    if from < 0 {
        return Err(StoreError::Corrupt);
    }
    if from == 0 {
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
        if pages == 0 {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL")?;
        }
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let start = usize::try_from(from).map_err(|_| StoreError::Corrupt)?;
    for steps in MIGRATIONS.iter().skip(start) {
        for statement in *steps {
            tx.execute_batch(statement)?;
        }
    }
    tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
    tx.commit()?;
    Ok(Migrated {
        from,
        to: SCHEMA_VERSION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_a_fresh_database_and_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(
            migrate(&mut conn).unwrap(),
            Migrated {
                from: 0,
                to: SCHEMA_VERSION
            }
        );
        assert_eq!(
            migrate(&mut conn).unwrap(),
            Migrated {
                from: SCHEMA_VERSION,
                to: SCHEMA_VERSION
            }
        );
    }

    #[test]
    fn refuses_a_newer_schema_without_touching_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA user_version = 99").unwrap();
        assert_eq!(
            migrate(&mut conn),
            Err(StoreError::NewerSchema {
                found: 99,
                supported: SCHEMA_VERSION
            })
        );
        assert_eq!(user_version(&conn).unwrap(), 99);
    }

    #[test]
    fn migration_count_matches_the_version() {
        assert_eq!(i64::try_from(MIGRATIONS.len()).unwrap(), SCHEMA_VERSION);
    }
}
