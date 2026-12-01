use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::sqlite::Snapshot;
use super::{HistoryEntry, is_web_url, webkit_to_unix_ms};

pub const CANCELLED: &str = "The import was cancelled";

pub fn read(profile: &Path) -> Result<Vec<HistoryEntry>, String> {
    read_cancellable(profile, &AtomicBool::new(false))
}

pub fn read_cancellable(profile: &Path, cancel: &AtomicBool) -> Result<Vec<HistoryEntry>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let file = profile.join("History");
    let db = Snapshot::copying_cancellable(&file, cancel)?;
    if !db.table_exists("urls") {
        return Err("History has no urls table".into());
    }
    let sql = "SELECT url, title, visit_count, last_visit_time FROM urls \
               WHERE hidden = 0 AND last_visit_time > 0 AND (url LIKE 'http://%' OR url LIKE 'https://%') \
               ORDER BY last_visit_time DESC";
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stopped = false;
    db.query_cancellable(sql, cancel, |row| {
        if seen.is_multiple_of(256) && cancel.load(Ordering::Acquire) {
            stopped = true;
            return false;
        }
        seen += 1;
        if let Some(url) = row.text("url").filter(|u| is_web_url(u)) {
            out.push(HistoryEntry {
                url,
                title: row.text("title").unwrap_or_default(),
                visits: row
                    .int("visit_count")
                    .unwrap_or(1)
                    .clamp(1, i64::from(u32::MAX)) as u32,
                last_visit_ms: row
                    .int("last_visit_time")
                    .and_then(webkit_to_unix_ms)
                    .unwrap_or(0.0),
            });
        }
        true
    })?;
    if stopped {
        return Err(CANCELLED.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import_readers::fixture;

    #[test]
    fn chrome_history_reads_web_pages_newest_first_and_leaves_the_file_alone() {
        let profile = fixture("home/Library/Application Support/Google/Chrome/Default");
        let before = std::fs::read(profile.join("History")).unwrap();
        let entries = read(&profile).unwrap();
        assert!(!entries.is_empty());
        assert!(
            entries
                .iter()
                .all(|e| is_web_url(&e.url) && e.last_visit_ms > 0.0)
        );
        assert!(
            entries
                .windows(2)
                .all(|w| w[0].last_visit_ms >= w[1].last_visit_ms)
        );
        assert_eq!(std::fs::read(profile.join("History")).unwrap(), before);
        assert!(!profile.join("History-journal").exists());
    }

    #[test]
    fn cancelling_stops_history_reading() {
        let profile = fixture("home/Library/Application Support/Google/Chrome/Default");
        let cancel = AtomicBool::new(true);
        assert_eq!(read_cancellable(&profile, &cancel).unwrap_err(), CANCELLED);
    }
}
