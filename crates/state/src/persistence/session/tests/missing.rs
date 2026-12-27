use super::*;
use crate::BrowserState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saved {
    No,
    Empty,
    Whole,
    InPart,
    Damaged,
}

use Saved::{Damaged, Empty, InPart, No, Whole};

fn page(name: &str) -> String {
    format!("https://{name}.test/")
}

fn session_of(name: &str, saved: Saved) -> Option<String> {
    let mut doc = if saved == Empty {
        whole(&[""])
    } else {
        whole(&[&page(name)])
    };
    doc["closedTabs"] = json!([{
        "id": "c1", "windowId": "w1", "index": 1, "closedAt": 3,
        "tab": {"url": page("closed"), "title": "Closed", "profileId": "default"}
    }]);
    doc["leftHistories"] = json!([{"profileId": "default", "key": "gone", "cleared": true}]);
    if saved == InPart {
        doc["tabs"].as_array_mut().unwrap().push(json!({"id": 5}));
    }
    match saved {
        No => None,
        Empty | Whole | InPart => Some(doc.to_string()),
        Damaged => Some("{\"version\": 12, \"tabs\": ".to_owned()),
    }
}

fn put(dir: &DataDir, name: &str, body: Option<String>) {
    if let Some(body) = body {
        dir.write_atomic(name, body.as_bytes()).unwrap();
    }
}

fn copy_of(name: &str, saved: Saved, days: i64) -> Option<String> {
    let at = NOW - days * BACKUP_EVERY_MS;
    session_of(name, saved).map(|session| format!("{{\"backupAt\":{at},\"session\":{session}}}"))
}

fn expected(
    session: Saved,
    recovery: Saved,
    newer: Saved,
    older: Saved,
    taken: bool,
) -> Option<&'static str> {
    if matches!(session, Empty | Whole | InPart) {
        return Some("session");
    }
    if matches!(recovery, Empty | Whole) {
        return Some("recovery");
    }
    let missing = session == No;
    if missing && recovery == InPart {
        return Some("recovery");
    }
    let copies = [("newer", newer), ("older", older)];
    let another_has_pages = copies
        .iter()
        .any(|(_, saved)| matches!(saved, Whole | InPart));
    let passed_over = missing && another_has_pages;
    let first = |wanted: &[Saved]| {
        let found = copies.iter().find(|(_, saved)| wanted.contains(saved));
        found.map(|(name, _)| *name)
    };
    let complete: &[Saved] = if passed_over {
        &[Whole]
    } else {
        &[Empty, Whole]
    };
    if missing && taken {
        return None;
    }
    let in_part = (recovery == InPart).then_some("recovery");
    first(complete).or(in_part).or_else(|| first(&[InPart]))
}

#[test]
fn every_mix_of_files_opens_the_session_it_should() {
    let every = [No, Empty, Whole, InPart, Damaged];
    let (mut opened_a_copy, mut stayed_empty) = (0, 0);
    let mixes = 5_usize.pow(4) * 2;
    for index in 0..mixes * 4 {
        let forms = index / mixes;
        let index = index % mixes;
        let form = |copy: Option<String>, which: usize| {
            let tables = (forms >> which) & 1 == 1;
            copy.map(|copy| if tables { in_tables(copy) } else { copy })
        };
        let pick = |place: u32| every[index / 5_usize.pow(place) % 5];
        let (session, recovery, newer, older) = (pick(0), pick(1), pick(2), pick(3));
        let taken = index >= 5_usize.pow(4);
        let case = format!(
            "session {session:?}, recovery {recovery:?}, newer copy {newer:?}, older copy {older:?}, taken by the guard {taken}, tables {forms}"
        );
        let folder = tempfile::tempdir().unwrap();
        let dir = DataDir::new(folder.path());
        put(&dir, SESSION, session_of("session", session));
        put(&dir, RECOVERY_SESSION, session_of("recovery", recovery));
        put(
            &dir,
            "session-backup-1.json",
            form(copy_of("older", older, 2), 0),
        );
        put(
            &dir,
            "session-backup-2.json",
            form(copy_of("newer", newer, 1), 1),
        );
        let options = LoadOptions {
            guard_took_session: taken,
            ..LoadOptions::default()
        };
        let loaded = load(&dir, options, NOW, |data| (data, 0));
        let expected = expected(session, recovery, newer, older, taken);
        let opened = loaded.value.tabs.values().next().map(|tab| tab.url.clone());
        let kind = |name: &str| match name {
            "session" => session,
            "recovery" => recovery,
            "newer" => newer,
            _ => older,
        };
        let shown = |name| match kind(name) {
            Empty => String::new(),
            _ => page(name),
        };
        assert_eq!(opened, expected.map(shown), "{case}");
        let backup = |name: &str| match &loaded.report.source {
            SessionSource::Backup { name: from, .. } => from == name,
            _ => false,
        };
        assert!(
            match expected {
                None => loaded.report.source == SessionSource::Fresh,
                Some("session") => loaded.report.source == SessionSource::Primary,
                Some("recovery") => backup(RECOVERY_SESSION),
                Some("newer") => backup("session-backup-2.json"),
                Some(_) => backup("session-backup-1.json"),
            },
            "{case}: {:?}",
            loaded.report.source
        );
        assert_eq!(
            loaded.report.source == SessionSource::Fresh,
            expected.is_none(),
            "{case}"
        );
        let from_a_copy = matches!(expected, Some("newer" | "older"));
        let closed = usize::from(expected.is_some() && !(from_a_copy && session == No));
        assert_eq!(loaded.value.closed.tabs.len(), closed, "{case}");
        assert_eq!(
            loaded.value.closed.left_histories.len(),
            usize::from(expected.is_some()),
            "{case}: histories still to be deleted"
        );
        opened_a_copy += usize::from(from_a_copy && session == No);
        stayed_empty += usize::from(expected.is_none());
    }
    assert!(opened_a_copy > 0 && stayed_empty > 0);
}

#[test]
fn a_missing_session_passes_over_copies_without_tabs_and_pins() {
    let mut new_tab = whole(&["chrome://newtab/"]);
    new_tab["settings"]["pageFrame"] = json!(8);
    let mut no_tab = whole(&[]);
    no_tab["windows"] = json!([]);
    for empty in [new_tab, no_tab] {
        let folder = tempfile::tempdir().unwrap();
        let dir = DataDir::new(folder.path());
        put(&dir, "session-backup-1.json", copy_of("kept", Whole, 9));
        for day in 2..=6 {
            let name = format!("{DAILY_BACKUP}{day}.json");
            put_backup(&dir, &name, NOW - (8 - day) * BACKUP_EVERY_MS, &empty);
        }
        let (data, report, _) = load_plain(&dir);
        assert_eq!(data.tabs[&TabId::new("t1")].url, page("kept"));
        assert!(
            matches!(&report.source, SessionSource::Backup { name, .. } if name == "session-backup-1.json")
        );

        dir.remove("session-backup-1.json").unwrap();
        let (_, report, _) = load_plain(&dir);
        assert!(
            matches!(&report.source, SessionSource::Backup { name, .. } if name == "session-backup-6.json"),
            "with no other copy, the newest empty one opens: {:?}",
            report.source
        );
    }
}

fn as_tables(mut session: Value) -> Value {
    for key in ["windows", "tabs", "groups", "splits"] {
        let rows = session[key].as_array().unwrap().clone();
        let table = rows
            .into_iter()
            .map(|row| (row["id"].to_string().replace('"', ""), row));
        session[key] = Value::Object(table.collect());
    }
    session
}

fn in_tables(copy: String) -> String {
    let Ok(mut doc) = serde_json::from_str::<Value>(&copy) else {
        return copy;
    };
    doc["session"] = as_tables(doc["session"].take());
    doc.to_string()
}

#[test]
fn copies_that_keep_their_rows_in_tables_count_like_any_other() {
    let empty = whole(&[""]);
    let [older, newer] = ["older", "newer"].map(|name| whole(&[&page(name)]));
    for (first, second, opened) in [
        (as_tables(older.clone()), empty.clone(), "older"),
        (older.clone(), as_tables(empty), "older"),
        (older.clone(), as_tables(newer.clone()), "newer"),
        (as_tables(older), newer, "newer"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let dir = DataDir::new(folder.path());
        put_backup(&dir, "session-backup-1.json", NOW - 2, &first);
        put_backup(&dir, "session-backup-2.json", NOW - 1, &second);
        let (data, report, _) = load_plain(&dir);
        assert_eq!(data.tabs[&TabId::new("t1")].url, page(opened), "{report:?}");
        assert_eq!(report.dropped_rows, 0);
    }
}

#[test]
fn a_copy_with_only_pins_counts_as_one_with_pages() {
    let mut parked = whole(&[]);
    parked["windows"] = json!([]);
    parked["parkedPins"] = json!({"default": {
        "tabs": [{"id": "p1", "url": page("pinned"), "title": "", "profileId": "default"}],
        "groups": []
    }});
    let mut pinned = whole(&[""]);
    pinned["tabs"][0]["pin"] = json!({"as": "row"});
    for only_pins in [parked, pinned] {
        let folder = tempfile::tempdir().unwrap();
        let dir = DataDir::new(folder.path());
        put(&dir, "session-backup-1.json", copy_of("older", Whole, 3));
        put_backup(&dir, "session-backup-2.json", NOW - 1, &only_pins);
        let (_, report, _) = load_plain(&dir);
        assert!(
            matches!(&report.source, SessionSource::Backup { name, .. } if name == "session-backup-2.json"),
            "{:?}",
            report.source
        );
    }
}

#[test]
fn a_missing_session_passes_over_a_damaged_newest_copy() {
    let folder = tempfile::tempdir().unwrap();
    let dir = DataDir::new(folder.path());
    put(&dir, "session-backup-1.json", copy_of("kept", Whole, 4));
    put(&dir, "session-backup-2.json", copy_of("in-part", InPart, 3));
    put(
        &dir,
        "session-backup-3.json",
        copy_of("damaged", Damaged, 2),
    );
    let (data, report, _) = load_plain(&dir);
    assert_eq!(data.tabs[&TabId::new("t1")].url, page("kept"));
    let name = "session-backup-1.json".to_owned();
    assert_eq!(report.source, SessionSource::Backup { name, age_days: 4 });
    assert_eq!(report.dropped_rows, 0);
}

#[test]
fn a_session_opened_from_a_copy_lists_nothing_as_closed() {
    let folder = tempfile::tempdir().unwrap();
    let dir = DataDir::new(folder.path());
    let mut doc: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/session-v12.json")).unwrap();
    let group =
        json!([{"id": "cg1", "group": {"id": "g1", "name": "Closed"}, "tabs": [], "closedAt": 3}]);
    doc["closedGroups"] = group.clone();
    doc["deletedGroups"] = group;
    let listed = |data: &SessionData| {
        let closed = &data.closed;
        [
            closed.tabs.len(),
            closed.windows.len(),
            closed.groups.len(),
            closed.deleted_groups.len(),
            closed.cleaned_tabs.len(),
        ]
    };
    put_backup(&dir, "session-backup-1.json", NOW - 1, &doc);
    let (data, _, _) = load_plain(&dir);
    assert_eq!(listed(&data), [0; 5]);
    assert!(!data.tabs.is_empty());

    put(&dir, SESSION, Some("{ cut".to_owned()));
    let (data, _, _) = load_plain(&dir);
    assert!(listed(&data).iter().all(|rows| *rows > 0));
}

#[test]
fn good_copies_outlast_eight_days_of_missing_sessions() {
    let folder = tempfile::tempdir().unwrap();
    let dir = DataDir::new(folder.path());
    for day in 1..=DAILY_BACKUPS_KEPT {
        let name = format!("{DAILY_BACKUP}{day}.json");
        let age = (DAILY_BACKUPS_KEPT - day + 1) as i64;
        put(&dir, &name, copy_of("kept", Whole, age));
    }
    for day in 0..=8 {
        let now = NOW + day * BACKUP_EVERY_MS;
        if dir.exists(SESSION) {
            dir.remove(SESSION).unwrap();
        }
        let mut loaded = load(&dir, LoadOptions::default(), now, |data| {
            BrowserState::hydrate(data, now)
        });
        assert!(matches!(loaded.report.source, SessionSource::Backup { .. }));
        loaded
            .files
            .save(&loaded.value.session_json(), now)
            .unwrap();
        let copies = backups(&dir, &[DAILY_BACKUP], now);
        if day == 0 {
            assert_eq!(copies.len(), DAILY_BACKUPS_KEPT + 1, "none goes at first");
        }
        assert!(copies.len() >= DAILY_BACKUPS_KEPT, "day {day}");
        for copy in copies {
            let tabs = copy.doc["tabs"].as_array().unwrap();
            assert_eq!(tabs.len(), 1, "day {day}: {}", copy.name);
            assert_eq!(tabs[0]["url"], page("kept"), "day {day}: {}", copy.name);
        }
    }
}

#[test]
fn a_copy_still_opens_fresh_windows_by_choice() {
    let folder = tempfile::tempdir().unwrap();
    let dir = DataDir::new(folder.path());
    let mut doc = whole(&[&page("kept")]);
    doc["settings"]["restoreSession"] = json!(false);
    put_backup(&dir, "session-backup-1.json", NOW - 1, &doc);
    let loaded = load(&dir, LoadOptions::default(), NOW, |data| {
        BrowserState::hydrate(data, NOW)
    });
    assert!(matches!(loaded.report.source, SessionSource::Backup { .. }));
    assert!(!loaded.value.settings.restore_session);
    assert!(loaded.value.windows.is_empty());
}
