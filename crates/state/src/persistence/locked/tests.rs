use super::*;
use crate::launch_rescue::{self, GuardNote, RECOVERY_FOLDER};
use crate::persistence::DataDir;
use crate::persistence::session::{
    BACKUP_EVERY_MS, LoadOptions, Loaded, SESSION, SessionData, SessionSource, load,
    older_build_document,
};
use parking_lot::Mutex;
use serde_json::json;
use std::fs;

mod unlisted;

const NOW: i64 = 1_795_656_501_578;
const BACKUP: &str = "session-backup-1.json";
const NEWER_BACKUP: &str = "session-backup-2.json";
const RECOVERY: &str = "session-recovery.json";

type Release = Box<dyn FnOnce() + Send>;
type Lock = fn(&Path) -> Release;
type Place = fn(&Path);

#[cfg(windows)]
fn whole_file(path: &Path) -> Release {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    let file = options.read(true).share_mode(0).open(path).unwrap();
    Box::new(move || drop(file))
}

#[cfg(windows)]
fn every_byte(path: &Path) -> Release {
    let file = File::open(path).unwrap();
    file.lock().unwrap();
    Box::new(move || file.unlock().unwrap())
}

#[cfg(windows)]
const LOCKS: [(Lock, i32); 2] = [(whole_file, 32), (every_byte, 33)];
#[cfg(windows)]
const HELD: fn(&io::Error) -> bool = platform::held_by_another_program;

#[cfg(unix)]
fn no_access(path: &Path) -> Release {
    use std::os::unix::fs::PermissionsExt;
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    set(path, 0o000);
    let path = path.to_path_buf();
    Box::new(move || set(&path, 0o600))
}

#[cfg(unix)]
const LOCKS: [(Lock, i32); 1] = [(no_access, libc::EACCES)];
#[cfg(unix)]
const HELD: fn(&io::Error) -> bool = |e| e.kind() == io::ErrorKind::PermissionDenied;

fn session(name: &str) -> String {
    json!({
        "version": 11,
        "profiles": {"default": {"id": "default", "name": "Personal", "color": "plum", "createdAt": 0}},
        "profileOrder": ["default"],
        "windows": [{
            "id": "w1",
            "kind": "main",
            "profileId": "default",
            "tabIds": ["t1"],
            "activeTabIds": {"default": "t1"},
            "createdAt": 1,
        }],
        "windowOrder": ["w1"],
        "tabs": [{
            "id": "t1",
            "windowId": "w1",
            "profileId": "default",
            "url": format!("https://{name}.example/"),
            "title": name,
            "page": {"kind": "idle"},
            "createdAt": 1,
            "lastActiveAt": 2,
        }],
    })
    .to_string()
}

fn backup(name: &str) -> String {
    let at = NOW - BACKUP_EVERY_MS / 2;
    format!("{{\"backupAt\":{at},\"session\":{}}}", session(name))
}

struct Locked {
    _dir: tempfile::TempDir,
    data: DataDir,
    release: Arc<Mutex<Option<Release>>>,
    pauses: Arc<Mutex<Vec<Duration>>>,
}

fn locked(files: &[(&str, &str)], name: &str, lock: (Lock, i32), released_at: usize) -> Locked {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        fs::write(dir.path().join(name), text).unwrap();
    }
    let path = dir.path().join(name);
    let release = Arc::new(Mutex::new(Some((lock.0)(&path))));
    assert_eq!(fs::read(&path).unwrap_err().raw_os_error(), Some(lock.1));
    let pauses = Arc::new(Mutex::new(Vec::new()));
    let mut data = DataDir::new(dir.path());
    let (held, seen) = (Arc::clone(&release), Arc::clone(&pauses));
    data.locks = LockWait {
        held: HELD,
        pause: Arc::new(move |pause| {
            let mut seen = seen.lock();
            seen.push(pause);
            if seen.len() == released_at
                && let Some(release) = held.lock().take()
            {
                release();
            }
        }),
        clock: {
            let start = Instant::now();
            let pauses = Arc::clone(&pauses);
            Arc::new(move || start + pauses.lock().iter().sum::<Duration>())
        },
    };
    Locked {
        _dir: dir,
        data,
        release,
        pauses,
    }
}

fn open(data: &DataDir) -> (String, Loaded<SessionData>) {
    let loaded = load(data, LoadOptions::default(), NOW, |data| (data, 0));
    assert_eq!(loaded.report.dropped_rows, 0);
    let url = loaded.value.tabs.values().next().unwrap().url.clone();
    (url, loaded)
}

#[test]
fn a_session_locked_for_a_moment_still_opens_and_is_not_replaced() {
    let (newest, older) = (session("newest"), backup("older"));
    let files = [(SESSION, newest.as_str()), (BACKUP, older.as_str())];
    for lock in LOCKS {
        for released_at in [1, PAUSES / 2, PAUSES] {
            let locked = locked(&files, SESSION, lock, released_at);
            let (url, mut loaded) = open(&locked.data);
            assert_eq!(url, "https://newest.example/");
            assert_eq!(loaded.report.source, SessionSource::Primary);
            assert_eq!(locked.pauses.lock().len(), released_at);
            loaded.files.save(&session("next"), NOW).unwrap();
            assert!(locked.data.list("session-unreadable-").is_empty());
        }
    }
}

#[test]
fn a_read_error_or_lock_that_outlasts_the_wait_opens_the_backup_and_keeps_the_session_aside() {
    let (newest, older) = (session("newest"), backup("older"));
    let files = [(SESSION, newest.as_str()), (BACKUP, older.as_str())];
    for lock in LOCKS {
        for held in [HELD, |_| false] {
            let mut locked = locked(&files, SESSION, lock, usize::MAX);
            locked.data.locks.held = held;
            let (url, mut loaded) = open(&locked.data);
            assert_eq!(url, "https://older.example/");
            assert_eq!(loaded.report.problem, Some("unreadable"));
            let waited: Duration = locked.pauses.lock().iter().sum();
            assert_eq!(waited, Duration::from_secs(1));
            assert!(loaded.files.save(&session("next"), NOW).is_err());
            locked.release.lock().take().unwrap()();
            loaded.files.save(&session("next"), NOW).unwrap();
            let aside = locked.data.list("session-unreadable-");
            assert_eq!(aside.len(), 1);
            let kept = locked.data.read(&aside[0], newest.len()).unwrap();
            assert_eq!(kept, Some(newest.clone().into_bytes()));
        }
    }
}

#[test]
fn backups_and_the_recovery_file_wait_out_a_lock_too() {
    let (recovery, older) = (session("recovery"), backup("older"));
    for lock in LOCKS {
        for (name, text) in [(RECOVERY, &recovery), (BACKUP, &older)] {
            let files = [(SESSION, "{ cut"), (name, text.as_str())];
            let locked = locked(&files, name, lock, 2);
            let (_, loaded) = open(&locked.data);
            assert!(
                matches!(&loaded.report.source, SessionSource::Backup { name: opened, .. } if opened == name)
            );
            assert_eq!(locked.pauses.lock().len(), 2);
        }
    }
}

#[test]
fn a_rescued_session_keeps_the_tab_choice_of_the_backup_it_opened() {
    let backup = |name: &str, unloaded: bool| {
        let mut doc: serde_json::Value = serde_json::from_str(&backup(name)).unwrap();
        doc["session"]["settings"]["restoreTabsUnloaded"] = unloaded.into();
        doc.to_string()
    };
    let stamp = "20261222-081500";
    let tried = json!({"setAside": stamp, "known": [stamp]}).to_string();
    let note = GuardNote {
        set_aside: false,
        settled_before: false,
    };
    for older_choice in [true, false] {
        let older = backup("older", older_choice);
        let newer = backup("newer", !older_choice);
        let files = [
            (SESSION, "{ cut"),
            (launch_rescue::TRIED, tried.as_str()),
            (BACKUP, older.as_str()),
            (NEWER_BACKUP, newer.as_str()),
        ];
        for lock in LOCKS {
            for configured in [None, Some(false), Some(true)] {
                let locked = locked(&files, NEWER_BACKUP, lock, PAUSES + 1);
                let aside = locked.data.root().join(RECOVERY_FOLDER).join(stamp);
                fs::create_dir_all(&aside).unwrap();
                fs::write(aside.join(SESSION), "{ cut").unwrap();
                let options = LoadOptions {
                    restore_tabs_unloaded: configured,
                    ..LoadOptions::default()
                };
                let opened = launch_rescue::open(locked.data.clone(), options, Some(note)).unwrap();
                assert!(opened.tabs_unloaded);
                let SessionSource::Backup { name, .. } = &opened.report.source else {
                    panic!("{:?}", opened.report);
                };
                let state = opened.store.snapshot();
                let saved = if name == BACKUP {
                    older_choice
                } else {
                    !older_choice
                };
                assert_eq!(
                    state.settings.restore_tabs_unloaded,
                    configured.unwrap_or(saved),
                    "{name}"
                );
                assert_eq!(name, BACKUP);
                assert!(state.tabs.values().all(|tab| !tab.page.has_page()));
                assert_eq!(locked.pauses.lock().len(), PAUSES);
                locked.release.lock().take().unwrap()();
            }
        }
    }
}

#[test]
fn a_session_file_that_fails_to_read_for_a_moment_still_opens() {
    let (newest, older, older_build) = (session("newest"), backup("older"), older_build_document());
    let recovery = SessionSource::Backup {
        name: RECOVERY.to_owned(),
        age_days: 0,
    };
    for (first, name, source) in [
        (newest.as_str(), SESSION, SessionSource::Primary),
        (
            "{\"version\":999}",
            older_build.as_str(),
            SessionSource::OlderBuild,
        ),
        ("{ cut", RECOVERY, recovery),
    ] {
        let files = [
            (SESSION, first),
            (name, newest.as_str()),
            (BACKUP, older.as_str()),
        ];
        for lock in LOCKS {
            for released_at in 1..=PAUSES {
                let mut locked = locked(&files, name, lock, released_at);
                locked.data.locks.held = |_| false;
                assert!(locked.data.read(name, newest.len()).is_err());
                assert!(locked.pauses.lock().is_empty());
                let (url, mut loaded) = open(&locked.data);
                assert_eq!(url, "https://newest.example/");
                assert_eq!(loaded.report.source, source);
                assert_eq!(locked.pauses.lock().len(), released_at);
                loaded.files.save(&session("next"), NOW).unwrap();
                let aside = locked.data.list("session-unreadable-");
                assert_eq!(aside.len(), usize::from(name == RECOVERY));
            }
        }
    }
}

fn simulated_wait() -> (LockWait, Arc<Mutex<Instant>>) {
    let time = Arc::new(Mutex::new(Instant::now()));
    let (now, paused) = (Arc::clone(&time), Arc::clone(&time));
    let wait = LockWait {
        held: |error| error.kind() == io::ErrorKind::WouldBlock,
        clock: Arc::new(move || *now.lock()),
        pause: Arc::new(move |pause| *paused.lock() += pause),
    };
    (wait, time)
}

#[test]
fn a_session_that_never_reads_is_not_tried_past_the_limit() {
    assert_eq!(LIMIT, Duration::from_secs(1));
    let file = tempfile::NamedTempFile::new().unwrap();
    for (slow, tries) in [
        (Duration::ZERO, PAUSES + 1),
        (Duration::from_millis(300), 4),
        (Duration::from_secs(10), 2),
    ] {
        let (wait, time) = simulated_wait();
        let mut attempts = 0;
        let result = wait.retry_session(file.path(), || {
            attempts += 1;
            *time.lock() += slow;
            Err::<Option<()>, _>(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(attempts, tries, "{slow:?}");
    }
}

#[test]
fn a_late_wakeup_stops_read_retries_but_keeps_the_windows_lock_wait() {
    let file = tempfile::NamedTempFile::new().unwrap();
    for (error, tries) in [
        (io::ErrorKind::PermissionDenied, 1),
        (io::ErrorKind::WouldBlock, PAUSES + 1),
    ] {
        let (mut wait, time) = simulated_wait();
        wait.pause = Arc::new(move |pause| *time.lock() += LIMIT + pause);
        let mut attempts = 0;
        let result = wait.retry_session(file.path(), || {
            attempts += 1;
            Err::<Option<()>, _>(error.into())
        });
        assert_eq!(result.unwrap_err().kind(), error);
        assert_eq!(attempts, tries);
    }
}

#[test]
fn a_lock_after_a_read_failure_cannot_extend_the_deadline() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let (wait, time) = simulated_wait();
    let mut attempts = 0;
    let result = wait.retry_session(file.path(), || {
        attempts += 1;
        match attempts {
            1 => Err(io::ErrorKind::PermissionDenied.into()),
            2 => {
                *time.lock() += LIMIT;
                Err(io::ErrorKind::WouldBlock.into())
            }
            _ => Ok(Some(())),
        }
    });
    assert!(result.is_err());
    assert_eq!(attempts, 2);
}

#[test]
fn every_mix_of_read_errors_locks_and_missing_files_preserves_the_session_outcome() {
    use io::ErrorKind::{PermissionDenied, WouldBlock};
    let file = tempfile::NamedTempFile::new().unwrap();
    let events = [
        Ok(None),
        Err(WouldBlock),
        Err(PermissionDenied),
        Ok(Some(())),
    ];
    for case in 0..events.len().pow(4) {
        let mut reads = [Ok(None); PAUSES + 1];
        for (index, read) in reads.iter_mut().take(4).enumerate() {
            *read = events[case / events.len().pow(index as u32) % events.len()];
        }
        let (wait, _) = simulated_wait();
        let mut attempts = 0;
        let outcome = wait.retry_session(file.path(), || {
            attempts += 1;
            reads[attempts - 1].map_err(io::Error::from)
        });
        let first = reads
            .iter()
            .position(|read| *read != Err(WouldBlock))
            .unwrap();
        let expected = if reads[first] == Err(PermissionDenied) {
            reads.iter().position(|read| *read == Ok(Some(())))
        } else {
            Some(first)
        };
        assert_eq!(
            attempts,
            expected.map_or(PAUSES + 1, |index| index + 1),
            "{reads:?}"
        );
        assert_eq!(
            outcome.ok(),
            expected.map(|index| reads[index].unwrap()),
            "{reads:?}"
        );
    }
}

#[test]
fn a_damaged_missing_or_irregular_session_is_not_waited_for() {
    let cases: [(Place, Option<&str>); 3] = [
        (|path| fs::write(path, "{ cut").unwrap(), Some("invalid")),
        (|path| fs::create_dir(path).unwrap(), Some("unreadable")),
        (|_| {}, None),
    ];
    for (place, problem) in cases {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(BACKUP), backup("older")).unwrap();
        place(&dir.path().join(SESSION));
        let mut data = DataDir::new(dir.path());
        data.locks.pause = Arc::new(move |_| panic!("waited for {problem:?}"));
        let loaded = load(&data, LoadOptions::default(), NOW, |data| (data, 0));
        assert_eq!(loaded.report.problem, problem);
        assert!(
            matches!(loaded.report.source, SessionSource::Backup { name, .. } if name == BACKUP)
        );
    }
}

#[test]
fn ordinary_reads_wait_only_for_a_windows_lock() {
    let wait = LockWait {
        held: platform::held_by_another_program,
        pause: Arc::new(|_| {}),
        ..LockWait::default()
    };
    for code in 0..2000 {
        let mut attempts = 0;
        let outcome = wait.retry(|| {
            attempts += 1;
            Err::<(), _>(io::Error::from_raw_os_error(code))
        });
        assert_eq!(outcome.unwrap_err().raw_os_error(), Some(code));
        let waits = cfg!(windows) && matches!(code, 32 | 33);
        assert_eq!(attempts, if waits { PAUSES + 1 } else { 1 }, "error {code}");
    }
}
