use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use rusqlite::{Connection, OpenFlags, Transaction, params};

use ardia_omnibox::safety::{LONGEST_TITLE, clamp_text, is_clean_id, is_clean_url};

use crate::error::{StoreError, StoreResult};
use crate::history::{Transition, keeps_url};
use crate::rows;
use crate::settings::{SettingKey, write_meta, write_setting};
use crate::tabs::{Tab, TabOrigin};

pub const EXPO_SCHEMA_VERSION: i64 = 2;
pub const IMPORT_MARKER: &str = "legacy.expo";
const LONGEST_STATE: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

struct Rows {
    tabs: Vec<Tab>,
    states: Vec<(String, Vec<u8>)>,
    visits: Vec<(String, String, i64, Option<String>, Transition)>,
    preferences: Vec<(SettingKey, String)>,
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

fn read_tabs(conn: &Connection, rows: &mut Rows) {
    let present = columns(conn, "tabs");
    if present.is_empty() {
        return;
    }
    let pinned = if present.iter().any(|c| c == "pinnedKey") {
        "pinnedKey"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT id, url, title, created, lastActive, archivedAt, position, profileSyncId, faviconUrl, \
         themeColorHex, snapshotFileName, origin, receivedKey, receivedFromDevice, {pinned} FROM tabs"
    );
    let Ok(mut statement) = conn.prepare(&sql) else {
        return;
    };
    let Ok(mapped) = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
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
        ))
    }) else {
        return;
    };
    for row in mapped {
        let Ok((
            id,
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
        )) = row
        else {
            rows.skipped = rows.skipped.saturating_add(1);
            continue;
        };
        let (Some(id), Some(url)) = (id, url) else {
            rows.skipped = rows.skipped.saturating_add(1);
            continue;
        };
        if !is_clean_id(&id) || !is_clean_url(&url) || url.is_empty() {
            rows.skipped = rows.skipped.saturating_add(1);
            continue;
        }
        let created = created.unwrap_or(0);
        rows.tabs.push(Tab {
            id,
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
        });
    }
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

fn read_states(conn: &Connection, rows: &mut Rows) {
    let Ok(mut statement) = conn.prepare("SELECT id, data FROM tab_state") else {
        return;
    };
    let Ok(mapped) = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, rusqlite::types::Value>(1)?,
        ))
    }) else {
        return;
    };
    for row in mapped {
        match row {
            Ok((Some(id), value)) if is_clean_id(&id) => match decode_state(value) {
                Some(data) => rows.states.push((id, data)),
                None => rows.skipped = rows.skipped.saturating_add(1),
            },
            _ => rows.skipped = rows.skipped.saturating_add(1),
        }
    }
}

fn read_visits(conn: &Connection, rows: &mut Rows) {
    let Ok(mut statement) = conn.prepare(
        "SELECT url, title, visitedAt, profileSyncId, transition FROM visits ORDER BY visitedAt, id",
    ) else {
        return;
    };
    let Ok(mapped) = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<i64>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    }) else {
        return;
    };
    for row in mapped {
        match row {
            Ok((Some(url), title, Some(at), space, transition)) if keeps_url(&url) => {
                rows.visits.push((
                    url,
                    clamp_text(&title.unwrap_or_default(), LONGEST_TITLE),
                    at,
                    space.filter(|s| is_clean_id(s)),
                    Transition::from_key(transition.as_deref().unwrap_or("other")),
                ));
            }
            _ => rows.skipped = rows.skipped.saturating_add(1),
        }
    }
}

fn preference_value(key: SettingKey, raw: &str) -> Option<String> {
    let mapped = match (key, raw) {
        (SettingKey::SwipeNavigation, "edges") => "screenEdges",
        (SettingKey::SwipeNavigation, "off") => "disabled",
        _ => raw,
    };
    key.parse(mapped).map(|_| mapped.to_owned())
}

fn read_preferences(conn: &Connection, rows: &mut Rows) {
    let Ok(mut statement) = conn.prepare("SELECT key, value FROM preferences") else {
        return;
    };
    let Ok(mapped) = statement.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
        ))
    }) else {
        return;
    };
    for row in mapped.flatten() {
        if let (Some(key), Some(raw)) = row
            && let Some(setting) = SettingKey::from_key(&key)
            && setting != SettingKey::LegacySettled
            && let Some(value) = preference_value(setting, &raw)
        {
            rows.preferences.push((setting, value));
        }
    }
}

fn read_all(path: &Path) -> Result<Rows, ImportOutcome> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).map_err(|_| ImportOutcome::Unreadable)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|_| ImportOutcome::Unreadable)?;
    if version > EXPO_SCHEMA_VERSION {
        return Err(ImportOutcome::Newer { found: version });
    }
    let mut rows = Rows {
        tabs: Vec::new(),
        states: Vec::new(),
        visits: Vec::new(),
        preferences: Vec::new(),
        skipped: 0,
    };
    read_tabs(&conn, &mut rows);
    read_states(&conn, &mut rows);
    read_visits(&conn, &mut rows);
    read_preferences(&conn, &mut rows);
    if rows.tabs.is_empty() && rows.visits.is_empty() && rows.preferences.is_empty() && version == 0
    {
        let tables: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .map_err(|_| ImportOutcome::Unreadable)?;
        if tables == 0 {
            return Err(ImportOutcome::NothingToImport);
        }
    }
    Ok(rows)
}

fn write_all(tx: &Transaction<'_>, rows: &Rows) -> StoreResult<ImportReport> {
    let mut report = ImportReport {
        skipped: rows.skipped,
        ..ImportReport::default()
    };
    let mut known: HashMap<&str, bool> = HashMap::new();
    for tab in &rows.tabs {
        let exists: bool = tx
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM tabs WHERE id = ?1)")?
            .query_row(params![tab.id], |row| row.get(0))?;
        if exists {
            report.skipped = report.skipped.saturating_add(1);
            continue;
        }
        rows::put_tab(tx, tab)?;
        known.insert(&tab.id, true);
        if tab.archived_at_ms.is_some() {
            report.archived = report.archived.saturating_add(1);
        } else {
            report.tabs = report.tabs.saturating_add(1);
        }
    }
    for (id, data) in &rows.states {
        if known.contains_key(id.as_str()) {
            rows::save_state(tx, id, Some(data))?;
            report.states = report.states.saturating_add(1);
        }
    }
    for (url, title, at, space, transition) in &rows.visits {
        tx.prepare_cached(
            "INSERT INTO visits (url, title, visited_ms, space_id, transition) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![url, title, at, space, transition.key()])?;
        report.visits = report.visits.saturating_add(1);
    }
    for (key, value) in &rows.preferences {
        let exists: bool = tx
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)")?
            .query_row(params![key.key()], |row| row.get(0))?;
        if !exists {
            write_setting(tx, *key, Some(value))?;
            report.settings = report.settings.saturating_add(1);
        }
    }
    Ok(report)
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
        let rows = match read_all(&copy) {
            Ok(rows) => rows,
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
                    db.write(move |tx| write_meta(tx, IMPORT_MARKER, marker))?;
                }
                return Ok(outcome);
            }
        };
        let report = db.write(move |tx| {
            let report = write_all(tx, &rows)?;
            write_meta(tx, IMPORT_MARKER, &report_json(&report))?;
            Ok(report)
        })?;
        Ok(ImportOutcome::Imported(report))
    })();
    let _ = fs::remove_dir_all(&staging);
    match outcome {
        Err(StoreError::Io(_)) if !source.exists() => Ok(ImportOutcome::NothingToImport),
        other => other,
    }
}
