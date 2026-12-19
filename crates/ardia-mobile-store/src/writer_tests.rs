use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use rusqlite::Connection;

use super::{MOST_PENDING_STEPS, OnError, Writer};
use crate::db::{Database, needs_check};
use crate::error::StoreError;

fn connection(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.busy_timeout(std::time::Duration::ZERO).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS t (v INTEGER NOT NULL)",
    )
    .unwrap();
    conn
}

fn recorder() -> (OnError, Arc<Mutex<Vec<StoreError>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (
        Arc::new(move |error: &StoreError| sink.lock().push(error.clone())),
        seen,
    )
}

fn insert(writer: &Writer, value: i64) {
    writer
        .enqueue(move |tx| {
            tx.execute("INSERT INTO t (v) VALUES (?1)", [value])?;
            Ok(())
        })
        .unwrap();
}

fn values(path: &Path) -> Vec<i64> {
    let conn = Connection::open(path).unwrap();
    let mut statement = conn.prepare("SELECT v FROM t ORDER BY rowid").unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_step_that_always_fails_is_dropped_and_reported_and_later_writes_still_land() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, seen) = recorder();
    let writer = Writer::spawn(connection(&path), on_error).unwrap();
    insert(&writer, 1);
    writer
        .enqueue(|_| Err(StoreError::Invalid("poison")))
        .unwrap();
    insert(&writer, 2);
    assert_eq!(writer.flush(), Err(StoreError::Invalid("poison")));
    insert(&writer, 3);
    writer.flush().unwrap();
    writer.close().unwrap();
    assert_eq!(values(&path), [1, 2, 3]);
    assert!(seen.lock().contains(&StoreError::Invalid("poison")));
}

#[test]
fn a_panicking_step_or_job_is_reported_and_the_writer_keeps_working() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, seen) = recorder();
    let writer = Writer::spawn(connection(&path), on_error).unwrap();
    insert(&writer, 1);
    writer.enqueue(|_| panic!("step")).unwrap();
    assert_eq!(writer.flush(), Err(StoreError::Panicked));
    let answer: Result<(), StoreError> = writer.call(|_| panic!("job"));
    assert_eq!(answer, Err(StoreError::Panicked));
    writer.post(|_| panic!("posted"));
    insert(&writer, 2);
    writer.flush().unwrap();
    assert!(!writer.is_closed());
    writer.close().unwrap();
    assert_eq!(values(&path), [1, 2]);
    assert!(
        seen.lock()
            .iter()
            .filter(|e| **e == StoreError::Panicked)
            .count()
            >= 2
    );
}

#[test]
fn writes_made_while_the_database_is_busy_wait_and_land_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, seen) = recorder();
    let writer = Writer::spawn(connection(&path), on_error).unwrap();
    let holder = connection(&path);
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    insert(&writer, 1);
    let later: Result<i64, StoreError> = writer.call(|conn| {
        conn.execute("INSERT INTO t (v) VALUES (2)", [])?;
        Ok(1)
    });
    assert_eq!(later, Err(StoreError::Busy));
    assert_eq!(writer.flush(), Err(StoreError::Busy));
    holder.execute_batch("COMMIT").unwrap();
    insert(&writer, 3);
    writer.flush().unwrap();
    writer.close().unwrap();
    assert_eq!(values(&path), [1, 3]);
    assert_eq!(seen.lock().first(), Some(&StoreError::Busy));
}

#[test]
fn a_long_outage_refuses_new_writes_at_the_cap_and_keeps_every_earlier_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, _) = recorder();
    let writer = Writer::spawn(connection(&path), on_error).unwrap();
    let holder = connection(&path);
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let cap = i64::try_from(MOST_PENDING_STEPS).unwrap();
    for value in 0..cap {
        insert(&writer, value);
    }
    let backlogged = StoreError::Backlogged {
        limit: u64::try_from(MOST_PENDING_STEPS).unwrap(),
    };
    assert_eq!(writer.has_room(), Err(backlogged.clone()));
    let refused = writer.enqueue(|tx| {
        tx.execute("INSERT INTO t (v) VALUES (-1)", [])?;
        Ok(())
    });
    assert_eq!(refused, Err(backlogged));
    writer
        .enqueue_keyed("setting".into(), |tx| {
            tx.execute("INSERT INTO t (v) VALUES (-2)", [])?;
            Ok(())
        })
        .unwrap();
    let _ = writer.flush();
    holder.execute_batch("COMMIT").unwrap();
    writer.flush().unwrap();
    assert_eq!(writer.has_room(), Ok(()));
    insert(&writer, cap);
    writer.close().unwrap();
    let mut expected: Vec<i64> = (0..cap).collect();
    expected.push(-2);
    expected.push(cap);
    assert_eq!(values(&path), expected);
}

#[test]
fn a_newer_keyed_write_replaces_the_waiting_one_and_takes_its_own_turn() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, _) = recorder();
    let writer = Writer::spawn(connection(&path), on_error).unwrap();
    let holder = connection(&path);
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let keyed = |value: i64| {
        writer
            .enqueue_keyed("tab-state:a".into(), move |tx| {
                tx.execute("INSERT INTO t (v) VALUES (?1)", [value])?;
                Ok(())
            })
            .unwrap();
    };
    keyed(1);
    insert(&writer, 2);
    keyed(3);
    let _ = writer.flush();
    holder.execute_batch("COMMIT").unwrap();
    writer.flush().unwrap();
    writer.close().unwrap();
    assert_eq!(values(&path), [2, 3]);
}

#[test]
fn a_row_that_does_not_decode_drops_only_its_step_and_keeps_the_file_trusted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, seen) = recorder();
    let db = Database::open(&path, false, on_error).unwrap();
    db.write(|tx| {
        tx.execute_batch(
            "CREATE TABLE t (v INTEGER NOT NULL); CREATE TABLE odd (v); INSERT INTO odd VALUES ('text')",
        )?;
        Ok(())
    })
    .unwrap();
    let writer = db.writer();
    insert(writer, 1);
    writer
        .enqueue(|tx| {
            let odd: i64 = tx.query_row("SELECT v FROM odd", [], |row| row.get(0))?;
            tx.execute("INSERT INTO t (v) VALUES (?1)", [odd])?;
            Ok(())
        })
        .unwrap();
    insert(writer, 2);
    assert_eq!(writer.flush(), Err(StoreError::Decode));
    insert(writer, 3);
    writer.flush().unwrap();
    assert!(!writer.is_closed());
    assert!(!needs_check(&path));
    assert!(seen.lock().contains(&StoreError::Decode));
    db.close().unwrap();
    assert_eq!(values(&path), [1, 2, 3]);
}

#[test]
fn corruption_found_while_running_stops_writes_and_marks_the_file_for_a_check() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.sqlite");
    let (on_error, seen) = recorder();
    let db = Database::open(&path, false, on_error.clone()).unwrap();
    db.writer().enqueue(|_| Err(StoreError::Corrupt)).unwrap();
    assert_eq!(db.writer().flush(), Err(StoreError::Corrupt));
    assert!(db.writer().is_closed());
    assert_eq!(db.write(|_| Ok(())), Err(StoreError::Corrupt));
    assert!(needs_check(&path));
    assert!(seen.lock().contains(&StoreError::Corrupt));
    let _ = db.close();
    drop(db);
    let reopened = Database::open(&path, false, on_error).unwrap();
    assert!(!needs_check(&path));
    reopened.close().unwrap();
}
