use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use rusqlite::{Connection, OpenFlags, Transaction, params};
use serde::{Deserialize, Serialize};

use ardia_omnibox::safety::{LONGEST_TITLE, clamp_text, is_clean_id, is_clean_url};

use crate::error::{StoreError, StoreResult};
use crate::history::{Transition, keeps_url};
use crate::rows;
use crate::settings::{SettingKey, write_meta, write_setting};
use crate::tabs::{Tab, TabOrigin};

pub const EXPO_SCHEMA_VERSION: i64 = 2;
pub const IMPORT_MARKER: &str = "legacy.expo";
const PROGRESS_MARKER: &str = "legacy.expo.progress";
const LONGEST_STATE: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportBatches {
    pub rows: u32,
    pub bytes: usize,
}

pub const IMPORT_BATCHES: ImportBatches = ImportBatches {
    rows: 500,
    bytes: 16 * 1024 * 1024,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub tabs: u32,
    pub archived: u32,
    pub states: u32,
    pub visits: u32,
    pub settings: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportOutcome {
    Imported(ImportReport),
    AlreadyImported,
    NothingToImport,
    Unreadable,
    Newer { found: i64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    #[default]
    Tabs,
    States,
    Visits,
    Preferences,
    Done,
}

impl Phase {
    fn next(self) -> Self {
        match self {
            Self::Tabs => Self::States,
            Self::States => Self::Visits,
            Self::Visits => Self::Preferences,
            Self::Preferences | Self::Done => Self::Done,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    phase: Phase,
    after: Option<String>,
    report: ImportReport,
}

enum Batch {
    Tabs(Vec<Tab>),
    States(Vec<(String, Vec<u8>)>),
    Visits(Vec<(String, String, i64, Option<String>, Transition)>),
    Preferences(Vec<(SettingKey, String)>),
}

struct Read {
    batch: Batch,
    last: Option<String>,
    exhausted: bool,
    skipped: u32,
}

fn copy_family(source: &Path, into: &Path) -> StoreResult<PathBuf> {
    fs::create_dir_all(into)?;
    let target = into.join("browser.db");
    for suffix in ["", "-wal", "-shm"] {
        let mut from = source.as_os_str().to_owned();
        from.push(suffix);
        let from = PathBuf::from(from);
        if from.exists() {
            let mut to = target.as_os_str().to_owned();
            to.push(suffix);
            fs::copy(&from, PathBuf::from(to))?;
        }
    }
    Ok(target)
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let Ok(mut statement) = conn.prepare(&format!("PRAGMA table_info({table})")) else {
        return Vec::new();
    };
    statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_or_default(|rows| rows.filter_map(Result::ok).collect())
}

fn finite(value: Option<f64>) -> f64 {
    value.filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value.filter(|v| is_clean_url(v) && !v.is_empty())
}

fn count_where(conn: &Connection, sql: &str) -> u32 {
    conn.query_row(sql, [], |row| row.get::<_, i64>(0))
        .ok()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

fn after_text(after: Option<&str>) -> &str {
    after.unwrap_or("")
}

fn after_number(after: Option<&str>) -> i64 {
    after.and_then(|a| a.parse().ok()).unwrap_or(i64::MIN)
}

type TabRow = (
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<f64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn tab_of(id: &str, row: TabRow) -> Option<Tab> {
    let (
        url,
        title,
        created,
        last,
        archived,
        position,
        space,
        favicon,
        theme,
        snapshot,
        origin,
        received,
        from,
        pinned,
    ) = row;
    let url = url?;
    if !is_clean_id(id) || !is_clean_url(&url) || url.is_empty() {
        return None;
    }
    let created = created.unwrap_or(0);
    Some(Tab {
        id: id.to_owned(),
        url,
        title: clamp_text(&title.unwrap_or_default(), LONGEST_TITLE),
        created_ms: created,
        last_active_ms: last.unwrap_or(created),
        archived_at_ms: archived,
        position: finite(position),
        space_id: space.filter(|s| is_clean_id(s)),
        favicon_url: clean_optional(favicon),
        theme_color: theme.filter(|t| t.len() <= 16 && t.is_ascii()),
        snapshot_file: clean_optional(snapshot),
        origin: TabOrigin::from_key(origin.as_deref().unwrap_or("typed")),
        received_key: received.filter(|k| is_clean_id(k)),
        received_from_device: from.filter(|d| is_clean_id(d)),
        pinned_key: pinned.filter(|k| is_clean_id(k)),
        is_private: false,
    })
}

fn read_tabs(conn: &Connection, after: Option<&str>, limits: ImportBatches) -> Option<Read> {
    let present = columns(conn, "tabs");
    if present.is_empty() {
        return None;
    }
    let pinned = if present.iter().any(|c| c == "pinnedKey") {
        "pinnedKey"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT id, url, title, created, lastActive, archivedAt, position, profileSyncId, faviconUrl, \
         themeColorHex, snapshotFileName, origin, receivedKey, receivedFromDevice, {pinned} FROM tabs \
         WHERE id > ?1 ORDER BY id LIMIT ?2"
    );
    let mut statement = conn.prepare(&sql).ok()?;
    let mapped = statement
        .query_map(params![after_text(after), limits.rows], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<f64>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, Option<String>>(12)?,
                    row.get::<_, Option<String>>(13)?,
                    row.get::<_, Option<String>>(14)?,
                ),
            ))
        })
        .ok()?;
    let mut read = Read {
        batch: Batch::Tabs(Vec::new()),
        last: None,
        exhausted: true,
        skipped: 0,
    };
    let mut tabs = Vec::new();
    let mut seen = 0u32;
    for row in mapped {
        seen = seen.saturating_add(1);
        let Ok((id, row)) = row else {
            read.skipped = read.skipped.saturating_add(1);
            continue;
        };
        match tab_of(&id, row) {
            Some(tab) => tabs.push(tab),
            None => read.skipped = read.skipped.saturating_add(1),
        }
        read.last = Some(id);
    }
    read.exhausted = seen < limits.rows || read.last.is_none();
    if read.exhausted {
        read.skipped = read.skipped.saturating_add(count_where(
            conn,
            "SELECT count(*) FROM tabs WHERE id IS NULL",
        ));
    }
    read.batch = Batch::Tabs(tabs);
    Some(read)
}

fn decode_state(value: rusqlite::types::Value) -> Option<Vec<u8>> {
    let bytes = match value {
        rusqlite::types::Value::Text(text) => base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()?,
        rusqlite::types::Value::Blob(blob) => blob,
        _ => return None,
    };
    (!bytes.is_empty() && bytes.len() <= LONGEST_STATE).then_some(bytes)
}

fn read_states(conn: &Connection, after: Option<&str>, limits: ImportBatches) -> Option<Read> {
    let mut statement = conn
        .prepare("SELECT id, data FROM tab_state WHERE id > ?1 ORDER BY id LIMIT ?2")
        .ok()?;
    let mut rows = statement
        .query(params![after_text(after), limits.rows])
        .ok()?;
    let mut read = Read {
        batch: Batch::States(Vec::new()),
        last: None,
        exhausted: false,
        skipped: 0,
    };
    let mut states = Vec::new();
    let mut seen = 0u32;
    let mut bytes = 0usize;
    loop {
        let Ok(Some(row)) = rows.next() else {
            read.exhausted = true;
            break;
        };
        seen = seen.saturating_add(1);
        let Ok(id) = row.get::<_, String>(0) else {
            read.skipped = read.skipped.saturating_add(1);
            continue;
        };
        let data = row
            .get::<_, rusqlite::types::Value>(1)
            .ok()
            .and_then(decode_state);
        match data {
            Some(data) if is_clean_id(&id) => {
                bytes = bytes.saturating_add(data.len());
                states.push((id.clone(), data));
            }
            _ => read.skipped = read.skipped.saturating_add(1),
        }
        read.last = Some(id);
        if bytes >= limits.bytes || seen >= limits.rows {
            break;
        }
    }
    if read.exhausted {
        read.skipped = read.skipped.saturating_add(count_where(
            conn,
            "SELECT count(*) FROM tab_state WHERE id IS NULL",
        ));
    }
    read.batch = Batch::States(states);
    Some(read)
}

fn read_visits(conn: &Connection, after: Option<&str>, limits: ImportBatches) -> Option<Read> {
    let mut statement = conn
        .prepare(
            "SELECT id, url, title, visitedAt, profileSyncId, transition FROM visits \
             WHERE id > ?1 ORDER BY id LIMIT ?2",
        )
        .ok()?;
    let mapped = statement
        .query_map(params![after_number(after), limits.rows], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .ok()?;
    let mut read = Read {
        batch: Batch::Visits(Vec::new()),
        last: None,
        exhausted: false,
        skipped: 0,
    };
    let mut visits = Vec::new();
    let mut seen = 0u32;
    for row in mapped {
        seen = seen.saturating_add(1);
        match row {
            Ok((id, Some(url), title, Some(at), space, transition)) => {
                if keeps_url(&url) {
                    visits.push((
                        url,
                        clamp_text(&title.unwrap_or_default(), LONGEST_TITLE),
                        at,
                        space.filter(|s| is_clean_id(s)),
                        Transition::from_key(transition.as_deref().unwrap_or("other")),
                    ));
                } else {
                    read.skipped = read.skipped.saturating_add(1);
                }
                read.last = Some(id.to_string());
            }
            Ok((id, ..)) => {
                read.skipped = read.skipped.saturating_add(1);
                read.last = Some(id.to_string());
            }
            Err(_) => read.skipped = read.skipped.saturating_add(1),
        }
    }
    read.exhausted = seen < limits.rows;
    read.batch = Batch::Visits(visits);
    Some(read)
}

fn preference_value(key: SettingKey, raw: &str) -> Option<String> {
    let mapped = match (key, raw) {
        (SettingKey::SwipeNavigation, "edges") => "screenEdges",
        (SettingKey::SwipeNavigation, "off") => "disabled",
        _ => raw,
    };
    key.parse(mapped).map(|_| mapped.to_owned())
}

fn read_preferences(conn: &Connection, after: Option<&str>, limits: ImportBatches) -> Option<Read> {
    let mut statement = conn
        .prepare("SELECT key, value FROM preferences WHERE key > ?1 ORDER BY key LIMIT ?2")
        .ok()?;
    let mapped = statement
        .query_map(params![after_text(after), limits.rows], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })
        .ok()?;
    let mut preferences = Vec::new();
    let mut last = None;
    let mut seen = 0u32;
    for row in mapped {
        seen = seen.saturating_add(1);
        let Ok((key, raw)) = row else {
            continue;
        };
        if let Some(raw) = raw
            && let Some(setting) = SettingKey::from_key(&key)
            && setting != SettingKey::LegacySettled
            && let Some(value) = preference_value(setting, &raw)
        {
            preferences.push((setting, value));
        }
        last = Some(key);
    }
    Some(Read {
        batch: Batch::Preferences(preferences),
        last,
        exhausted: seen < limits.rows,
        skipped: 0,
    })
}

fn read_batch(
    conn: &Connection,
    phase: Phase,
    after: Option<&str>,
    limits: ImportBatches,
) -> Option<Read> {
    match phase {
        Phase::Tabs => read_tabs(conn, after, limits),
        Phase::States => read_states(conn, after, limits),
        Phase::Visits => read_visits(conn, after, limits),
        Phase::Preferences => read_preferences(conn, after, limits),
        Phase::Done => None,
    }
}

fn open_source(path: &Path) -> Result<Connection, ImportOutcome> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).map_err(|_| ImportOutcome::Unreadable)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|_| ImportOutcome::Unreadable)?;
    if version > EXPO_SCHEMA_VERSION {
        return Err(ImportOutcome::Newer { found: version });
    }
    let tables: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
        .map_err(|_| ImportOutcome::Unreadable)?;
    if tables == 0 {
        return Err(ImportOutcome::NothingToImport);
    }
    Ok(conn)
}

fn write_batch(tx: &Transaction<'_>, batch: &Batch, report: &mut ImportReport) -> StoreResult<()> {
    match batch {
        Batch::Tabs(tabs) => {
            for tab in tabs {
                let exists: bool = tx
                    .prepare_cached("SELECT EXISTS (SELECT 1 FROM tabs WHERE id = ?1)")?
                    .query_row(params![tab.id], |row| row.get(0))?;
                if exists {
                    report.skipped = report.skipped.saturating_add(1);
                    continue;
                }
                rows::put_tab(tx, tab)?;
                if tab.archived_at_ms.is_some() {
                    report.archived = report.archived.saturating_add(1);
                } else {
                    report.tabs = report.tabs.saturating_add(1);
                }
            }
        }
        Batch::States(states) => {
            for (id, data) in states {
                let wanted: bool = tx
                    .prepare_cached(
                        "SELECT EXISTS (SELECT 1 FROM tabs WHERE id = ?1) \
                         AND NOT EXISTS (SELECT 1 FROM tab_state WHERE id = ?1)",
                    )?
                    .query_row(params![id], |row| row.get(0))?;
                if wanted {
                    rows::save_state(tx, id, Some(data))?;
                    report.states = report.states.saturating_add(1);
                }
            }
        }
        Batch::Visits(visits) => {
            for (url, title, at, space, transition) in visits {
                tx.prepare_cached(
                    "INSERT INTO visits (url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute(params![url, title, at, space, transition.key()])?;
                report.visits = report.visits.saturating_add(1);
            }
        }
        Batch::Preferences(preferences) => {
            for (key, value) in preferences {
                let exists: bool = tx
                    .prepare_cached("SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)")?
                    .query_row(params![key.key()], |row| row.get(0))?;
                if !exists {
                    write_setting(tx, *key, Some(value))?;
                    report.settings = report.settings.saturating_add(1);
                }
            }
        }
    }
    Ok(())
}

fn progress_json(progress: &Progress) -> StoreResult<String> {
    serde_json::to_string(progress).map_err(|_| StoreError::Invalid("import progress"))
}

fn stream(
    db: &crate::db::Database,
    conn: &Connection,
    limits: ImportBatches,
) -> StoreResult<ImportReport> {
    let mut progress = db
        .read(|conn| crate::settings::read_meta(conn, PROGRESS_MARKER))?
        .and_then(|json| serde_json::from_str::<Progress>(&json).ok())
        .unwrap_or_default();
    while progress.phase != Phase::Done {
        let read = read_batch(conn, progress.phase, progress.after.as_deref(), limits);
        let mut next = progress.clone();
        let batch = if let Some(read) = read {
            next.report.skipped = next.report.skipped.saturating_add(read.skipped);
            if read.exhausted {
                next.phase = next.phase.next();
                next.after = None;
            } else {
                next.after = read.last;
            }
            Some(read.batch)
        } else {
            next.phase = next.phase.next();
            next.after = None;
            None
        };
        progress = db.write(move |tx| {
            if let Some(batch) = &batch {
                write_batch(tx, batch, &mut next.report)?;
            }
            write_meta(tx, PROGRESS_MARKER, &progress_json(&next)?)?;
            Ok(next)
        })?;
    }
    Ok(progress.report)
}

fn remove_meta(tx: &Transaction<'_>, key: &str) -> StoreResult<()> {
    tx.execute("DELETE FROM meta WHERE key = ?1", params![key])?;
    Ok(())
}

fn report_json(report: &ImportReport) -> String {
    format!(
        "{{\"tabs\":{},\"archived\":{},\"states\":{},\"visits\":{},\"settings\":{},\"skipped\":{}}}",
        report.tabs, report.archived, report.states, report.visits, report.settings, report.skipped
    )
}

pub fn import(
    db: &crate::db::Database,
    source: &Path,
    scratch: &Path,
    now_ms: i64,
) -> StoreResult<ImportOutcome> {
    if db
        .read(|conn| crate::settings::read_meta(conn, IMPORT_MARKER))?
        .is_some()
    {
        return Ok(ImportOutcome::AlreadyImported);
    }
    if !source.exists() {
        return Ok(ImportOutcome::NothingToImport);
    }
    let staging = scratch.join(format!("LegacyImport-{now_ms}"));
    let outcome = (|| -> StoreResult<ImportOutcome> {
        let copy = copy_family(source, &staging)?;
        let conn = match open_source(&copy) {
            Ok(conn) => conn,
            Err(outcome) => {
                if matches!(
                    outcome,
                    ImportOutcome::Unreadable | ImportOutcome::NothingToImport
                ) {
                    let marker = if outcome == ImportOutcome::Unreadable {
                        "unreadable"
                    } else {
                        "empty"
                    };
                    db.write(move |tx| {
                        write_meta(tx, IMPORT_MARKER, marker)?;
                        remove_meta(tx, PROGRESS_MARKER)
                    })?;
                }
                return Ok(outcome);
            }
        };
        let report = stream(db, &conn, IMPORT_BATCHES)?;
        drop(conn);
        let json = report_json(&report);
        db.write(move |tx| {
            write_meta(tx, IMPORT_MARKER, &json)?;
            remove_meta(tx, PROGRESS_MARKER)
        })?;
        Ok(ImportOutcome::Imported(report))
    })();
    let _ = fs::remove_dir_all(&staging);
    match outcome {
        Err(StoreError::Io(_)) if !source.exists() => Ok(ImportOutcome::NothingToImport),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::db::Database;

    fn source_with_visits(path: &Path, count: i64) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE visits (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visitedAt INTEGER, profileSyncId TEXT, transition TEXT);
             PRAGMA user_version = 2;",
        )
        .unwrap();
        for n in 1..=count {
            conn.execute(
                "INSERT INTO visits VALUES (?1, ?2, 'V', ?3, NULL, 'link')",
                params![n, format!("https://v{n}.example/"), n],
            )
            .unwrap();
        }
    }

    fn visit_count(db: &Database) -> i64 {
        db.read(|conn| Ok(conn.query_row("SELECT count(*) FROM visits", [], |row| row.get(0))?))
            .unwrap()
    }

    fn family_state(source: &Path) -> Vec<(String, Vec<u8>, u64, std::time::SystemTime)> {
        use std::os::unix::fs::MetadataExt;
        ["", "-wal", "-shm"]
            .iter()
            .map(|suffix| {
                let mut name = source.as_os_str().to_owned();
                name.push(suffix);
                let path = PathBuf::from(name);
                let meta = fs::metadata(&path).unwrap();
                (
                    (*suffix).to_owned(),
                    fs::read(&path).unwrap(),
                    meta.ino(),
                    meta.modified().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn the_expo_database_and_its_wal_and_shm_are_never_changed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("browser.db");
        let writer = Connection::open(&source).unwrap();
        writer
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
            .unwrap();
        writer
            .execute_batch(
                "CREATE TABLE visits (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visitedAt INTEGER, profileSyncId TEXT, transition TEXT);
                 PRAGMA user_version = 2;
                 INSERT INTO visits VALUES (1, 'https://example.com/', 'In the WAL', 10, NULL, 'link');",
            )
            .unwrap();
        let before = family_state(&source);
        assert!(before.iter().all(|(_, bytes, _, _)| !bytes.is_empty()));
        let db = Database::open(&dir.path().join("store.sqlite"), false, Arc::new(|_| {})).unwrap();
        let scratch = dir.path().join("scratch");
        let ImportOutcome::Imported(report) = import(&db, &source, &scratch, 5).unwrap() else {
            panic!("expected the import to finish");
        };
        assert_eq!(report.visits, 1);
        assert_eq!(family_state(&source), before);
        assert_eq!(
            import(&db, &source, &scratch, 6).unwrap(),
            ImportOutcome::AlreadyImported
        );
        assert_eq!(family_state(&source), before);
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("browser.db"))
            .collect();
        names.sort();
        assert_eq!(names, ["browser.db", "browser.db-shm", "browser.db-wal"]);
        drop(writer);
    }

    #[test]
    fn an_interrupted_import_resumes_from_its_checkpoint_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("browser.db");
        source_with_visits(&source, 7);
        let db = Database::open(&dir.path().join("store.sqlite"), false, Arc::new(|_| {})).unwrap();
        let conn = open_source(&source).unwrap();
        let small = ImportBatches { rows: 3, bytes: 1 };
        let first = read_batch(&conn, Phase::Visits, None, small).unwrap();
        assert!(!first.exhausted);
        let mut done = Progress {
            phase: Phase::Visits,
            after: first.last.clone(),
            report: ImportReport::default(),
        };
        db.write(move |tx| {
            write_batch(tx, &first.batch, &mut done.report)?;
            write_meta(tx, PROGRESS_MARKER, &progress_json(&done)?)
        })
        .unwrap();
        assert_eq!(visit_count(&db), 3);
        drop(conn);
        let scratch = dir.path().join("scratch");
        let ImportOutcome::Imported(report) = import(&db, &source, &scratch, 5).unwrap() else {
            panic!("expected the import to finish");
        };
        assert_eq!(report.visits, 7);
        assert_eq!(visit_count(&db), 7);
        assert!(
            db.read(|conn| crate::settings::read_meta(conn, PROGRESS_MARKER))
                .unwrap()
                .is_none()
        );
    }
}
