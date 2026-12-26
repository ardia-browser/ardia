#[cfg_attr(windows, path = "launch_guard/windows.rs")]
#[cfg_attr(not(windows), path = "launch_guard/unsupported.rs")]
mod adapter;

pub(crate) use adapter::note;
use ardia_state::DataDir;
use ardia_state::persistence::{Limits, PersistError};
use ardia_telemetry::{Client, Consent, native_crash, still_valid};
use serde_json::{Map, Value, json};
use std::time::Duration;

const START_FAILURE: &str = "start-failure.json";
const CLAIMED: &str = "start-failure.sending.json";
const QUEUE_WAIT: Duration = Duration::from_secs(5);

fn start_failure_props(record: &Value) -> Option<Map<String, Value>> {
    let kind = record["kind"]
        .as_str()
        .filter(|kind| ["library", "mismatch", "refused"].contains(kind))?;
    Some(Map::from_iter([
        ("kind".to_owned(), json!(kind)),
        ("code".to_owned(), json!(record["code"].as_i64()?)),
        (
            "blocked_by_policy".to_owned(),
            json!(record["blockedByPolicy"].as_bool()?),
        ),
    ]))
}

fn claim_start_failure(client: &Client, dir: &DataDir) -> Result<i64, PersistError> {
    let claimed = dir.path(CLAIMED)?;
    if !claimed.try_exists()? {
        let left = dir.path(START_FAILURE)?;
        client
            .write_under_profile(|| std::fs::rename(left, &claimed))
            .ok_or(PersistError::Fenced)??;
    }
    let written = claimed.metadata()?.modified()?;
    let since_epoch = written
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Ok(since_epoch.as_millis() as i64)
}

fn send_start_failures(
    client: &Client,
    dir: &DataDir,
    consent: Option<&Consent>,
) -> Result<(), PersistError> {
    for left in [CLAIMED, START_FAILURE] {
        if dir.exists(left) && !send_start_failure(client, dir, consent)? {
            break;
        }
    }
    Ok(())
}

fn send_start_failure(
    client: &Client,
    dir: &DataDir,
    consent: Option<&Consent>,
) -> Result<bool, PersistError> {
    let written = claim_start_failure(client, dir)?;
    let since = client.saved_number("sharingSince").unwrap_or(0);
    let record = if still_valid(consent)
        && since < written
        && written <= crate::telemetry_events::now_ms()
    {
        match dir.read_json(CLAIMED, Limits::DOCUMENT) {
            Err(PersistError::Json(_)) => None,
            read => read?,
        }
    } else {
        None
    };
    let Some(props) = record.as_ref().and_then(start_failure_props) else {
        return remove_claimed(client, dir);
    };
    let dir = dir.clone();
    let failure = native_crash::start_failure(client, written, props, consent);
    Ok(failure.send(QUEUE_WAIT, move |client| {
        remove_claimed(client, &dir).unwrap_or_else(|problem| {
            log::warn!("couldn't remove the record of a failed start: {problem}");
            false
        })
    }))
}

fn remove_claimed(client: &Client, dir: &DataDir) -> Result<bool, PersistError> {
    client
        .write_under_profile(|| dir.remove(CLAIMED))
        .ok_or(PersistError::Fenced)?
}

pub(crate) fn report_start_failure(client: &Client) {
    if adapter::RECORDS_FAILED_STARTS {
        look_for_start_failures(client);
    }
}

fn look_for_start_failures(client: &Client) {
    let dir = DataDir::new(client.data_dir());
    client.every(Duration::ZERO, Some(ardia_telemetry::HOUR), move || {
        if ![START_FAILURE, CLAIMED].iter().any(|name| dir.exists(name)) {
            return;
        }
        let dir = dir.clone();
        let token = crate::counted::token();
        let look = move || {
            if let Some(client) = ardia_telemetry::client()
                && let Err(problem) =
                    send_start_failures(&client, &dir, crate::counted::token().as_ref())
            {
                log::warn!("couldn't finish with the last failed start yet: {problem}");
            }
        };
        if let Err(problem) = crate::counted::utility_under("ardia-start-failure", token, look) {
            log::warn!("couldn't look at the last failed start: {problem}");
        }
    });
}

#[cfg(test)]
mod start_failure_tests {
    use super::*;
    use crate::telemetry::test_client::{Started, start_isolated};
    use ardia_telemetry::SharingSource;
    use ardia_telemetry::client::QUEUE_DOC;
    use std::time::{Instant, SystemTime};

    const SETTLE: Duration = Duration::from_secs(60);
    const BLOCKED: &str = "{\"kind\":\"library\",\"code\":4551,\"blockedByPolicy\":true}\n";
    const REFUSED: &str = "{\"kind\":\"refused\",\"code\":1,\"blockedByPolicy\":false}\n";

    fn fail_a_start(started: &Started) -> DataDir {
        let dir = DataDir::new(started.client.data_dir());
        leave(&dir, BLOCKED, SystemTime::now());
        dir
    }

    fn leave(dir: &DataDir, record: &str, at: SystemTime) {
        dir.write_atomic(START_FAILURE, record.as_bytes()).unwrap();
        std::fs::File::options()
            .write(true)
            .open(dir.path(START_FAILURE).unwrap())
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    pub(super) fn look(started: &Started, dir: &DataDir) {
        let consent = ardia_telemetry::consent_now();
        let _ = send_start_failures(&started.client, dir, consent.as_ref());
    }

    fn left(dir: &DataDir) -> [bool; 2] {
        [START_FAILURE, CLAIMED].map(|name| dir.exists(name))
    }

    fn queued(dir: &DataDir) -> Vec<Value> {
        let queue = dir.read_json(QUEUE_DOC, Limits::DOCUMENT).ok().flatten();
        let events = queue.and_then(|queue| queue["events"].as_array().cloned());
        let mut events = events.unwrap_or_default();
        events.retain(|event| event["event"] == "app_start_failed");
        events
    }

    fn listed(started: &Started) -> Vec<Value> {
        let _ = started.client.persist_now(SETTLE);
        let local = started.client.data_dir().join("Telemetry").join("local");
        let (kept, _) = crate::report_local::collect(&local, 0);
        let kept = String::from_utf8(kept).unwrap();
        let lines = kept.lines().map(|line| serde_json::from_str(line).unwrap());
        lines
            .filter(|line: &Value| line["event"] == "app_start_failed" && line["sent"] == true)
            .collect()
    }

    fn block_the_queue(dir: &DataDir) -> std::path::PathBuf {
        let queue = dir.path(QUEUE_DOC).unwrap();
        let _ = std::fs::remove_file(&queue);
        std::fs::create_dir_all(queue.join("in the way")).unwrap();
        queue
    }

    pub(super) fn left_after_a_start(start: fn(&Client), wait: Duration) -> bool {
        let started = start_isolated(true);
        let dir = fail_a_start(&started);
        start(&started.client);
        let (done, finished) = std::sync::mpsc::channel();
        started.client.every(Duration::ZERO, None, move || {
            let _ = done.send(());
        });
        finished.recv_timeout(SETTLE).unwrap();
        let deadline = Instant::now() + wait;
        while left(&dir) != [false; 2] && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        left(&dir) != [false; 2]
    }

    #[test]
    fn the_look_at_start_sends_and_removes_the_record() {
        assert!(!left_after_a_start(look_for_start_failures, SETTLE));
    }

    #[test]
    fn a_failed_start_is_sent_once_only_while_sharing_is_on_and_removed() {
        for sharing in [true, false] {
            let started = start_isolated(sharing);
            let dir = fail_a_start(&started);
            look(&started, &dir);
            assert_eq!(left(&dir), [false; 2]);
            look(&started, &dir);
            assert!(started.client.persist_now(SETTLE));
            assert_eq!(queued(&dir).len(), usize::from(sharing));
        }
    }

    #[test]
    fn a_record_from_before_this_sharing_period_is_removed_unsent() {
        type Change = fn(&Client);
        let cases: [(bool, Change); 2] = [
            (false, |client| {
                client.set_sharing(true, SharingSource::Settings, None)
            }),
            (true, |client| drop(client.replace_install_id())),
        ];
        for (sharing, change) in cases {
            for claimed in [false, true] {
                let mut started = start_isolated(sharing);
                let dir = fail_a_start(&started);
                if claimed {
                    claim_start_failure(&started.client, &dir).unwrap();
                }
                change(&started.client);
                started.restart();
                assert!(started.client.is_sharing());
                look(&started, &dir);
                assert_eq!(left(&dir), [false; 2]);
                assert!(started.client.persist_now(SETTLE));
                assert!(queued(&dir).is_empty());
            }
        }
    }

    #[test]
    fn only_a_start_that_failed_after_a_feedback_report_carries_its_number() {
        for (age, report) in [(3600, None), (0, Some("FB-1"))] {
            let started = start_isolated(true);
            let dir = DataDir::new(started.client.data_dir());
            started.client.start_watch("FB-1", 1);
            leave(&dir, BLOCKED, SystemTime::now() - Duration::from_secs(age));
            look(&started, &dir);
            assert!(started.client.persist_now(SETTLE));
            let sent = queued(&dir);
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0]["properties"]["watch_report"].as_str(), report);
        }
    }

    #[test]
    fn a_record_whose_event_cannot_be_saved_is_sent_again_as_the_same_event() {
        let mut started = start_isolated(true);
        let dir = fail_a_start(&started);
        let queue = block_the_queue(&dir);
        for _ in 0..3 {
            look(&started, &dir);
            assert_eq!(left(&dir), [false, true]);
            assert!(listed(&started).is_empty());
        }
        std::fs::remove_dir_all(&queue).unwrap();
        assert!(started.client.persist_now(SETTLE));
        let first = queued(&dir);
        assert_eq!(first.len(), 1);
        block_the_queue(&dir);
        started.restart_spelled_differently();
        std::fs::remove_dir_all(&queue).unwrap();
        assert!(started.client.persist_now(SETTLE));
        assert!(queued(&dir).is_empty(), "the event was lost with the queue");
        look(&started, &dir);
        assert_eq!(left(&dir), [false; 2]);
        let again = queued(&dir);
        assert_eq!(again.len(), 1);
        for field in ["uuid", "timestamp"] {
            assert!(first[0][field].is_string());
            assert_eq!(again[0][field], first[0][field]);
        }
        assert_eq!(listed(&started).len(), 1);
    }

    #[test]
    fn a_report_saved_before_a_restart_is_listed_as_it_was_saved() {
        let mut started = start_isolated(true);
        let dir = fail_a_start(&started);
        let written = claim_start_failure(&started.client, &dir).unwrap();
        let consent = ardia_telemetry::consent_now();
        let failure =
            native_crash::start_failure(&started.client, written, Map::new(), consent.as_ref());
        assert!(!failure.send(SETTLE, |_| false), "its record stays");
        let saved = queued(&dir);
        started.restart();
        started.client.start_watch("FB-1", 1);
        look(&started, &dir);
        assert_eq!(left(&dir), [false; 2]);
        assert_eq!(queued(&dir), saved);
        let listed = listed(&started);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["properties"], saved[0]["properties"]);
    }

    #[test]
    fn a_sent_failure_is_listed_as_of_now() {
        let started = start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        let now = crate::telemetry_events::now_ms();
        leave(
            &dir,
            BLOCKED,
            SystemTime::now() - 48 * ardia_telemetry::HOUR,
        );
        look(&started, &dir);
        let listed = listed(&started);
        assert_eq!(listed.len(), 1);
        assert!(listed[0]["at"].as_i64() >= Some(now));
    }

    #[test]
    fn a_record_a_full_channel_refused_is_kept_for_the_next_look() {
        let started = start_isolated(true);
        let dir = fail_a_start(&started);
        let (held, holding) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let released = parking_lot::Mutex::new(released);
        started.client.every(Duration::ZERO, None, move || {
            let _ = held.send(());
            let _ = released.lock().recv();
        });
        holding.recv_timeout(SETTLE).unwrap();
        for _ in 0..5_000 {
            started.client.flush();
        }
        look(&started, &dir);
        assert_eq!(left(&dir), [false, true]);
        drop(release);
        assert!(started.client.persist_now(SETTLE));
        assert!(queued(&dir).is_empty());
        look(&started, &dir);
        assert_eq!(left(&dir), [false; 2]);
        assert_eq!(queued(&dir).len(), 1);
    }

    #[test]
    fn a_second_failed_start_waits_for_the_first_and_leaves_in_the_same_look() {
        let started = start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        let now = SystemTime::now();
        leave(&dir, BLOCKED, now - Duration::from_secs(2));
        let queue = block_the_queue(&dir);
        look(&started, &dir);
        leave(&dir, REFUSED, now - Duration::from_secs(1));
        look(&started, &dir);
        assert_eq!(left(&dir), [true, true]);
        std::fs::remove_dir_all(queue).unwrap();
        look(&started, &dir);
        assert_eq!(left(&dir), [false; 2]);
        let sent = queued(&dir);
        let kinds: Vec<_> = sent.iter().map(|e| &e["properties"]["kind"]).collect();
        assert_eq!(kinds, ["library", "refused"]);
    }

    #[test]
    fn nothing_is_touched_once_shutdown_has_ended_all_writes() {
        for claimed in [false, true] {
            let started = start_isolated(false);
            let dir = fail_a_start(&started);
            if claimed {
                claim_start_failure(&started.client, &dir).unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            assert!(started.client.seal_by(deadline));
            look(&started, &dir);
            assert_eq!(left(&dir), [!claimed, claimed]);
        }
    }

    #[test]
    fn a_record_dated_in_the_future_is_removed_unsent() {
        let started = start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        leave(&dir, BLOCKED, SystemTime::now() + ardia_telemetry::HOUR);
        look(&started, &dir);
        assert_eq!(left(&dir), [false; 2]);
        assert!(started.client.persist_now(SETTLE));
        assert!(queued(&dir).is_empty());
    }

    #[test]
    fn only_the_kind_the_code_and_the_block_leave_the_record() {
        let started = start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        let mut written = SystemTime::now();
        let mut take = |record: &str| {
            written -= Duration::from_secs(1);
            leave(&dir, record, written);
            let before = queued(&dir).len();
            look(&started, &dir);
            assert_eq!(left(&dir), [false; 2], "{record}");
            queued(&dir).get(before).map(|event| {
                let sent = &event["properties"];
                assert!(!event.to_string().contains("Ann"));
                json!([sent["kind"], sent["code"], sent["blocked_by_policy"]])
            })
        };
        assert_eq!(take(BLOCKED), Some(json!(["library", 4551, true])));
        assert_eq!(
            take(r#"{"kind":"refused","code":-2,"blockedByPolicy":false,"path":"C:\\Users\\Ann"}"#),
            Some(json!(["refused", -2, false]))
        );
        for odd in [
            "",
            "{",
            "[]",
            r#"{"kind":"C:\\Users\\Ann","code":1,"blockedByPolicy":false}"#,
            r#"{"kind":"library","code":"Ann","blockedByPolicy":false}"#,
            r#"{"kind":"library","code":1,"blockedByPolicy":"Ann"}"#,
        ] {
            assert_eq!(take(odd), None, "{odd}");
        }
    }
}
