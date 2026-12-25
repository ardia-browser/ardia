#[cfg_attr(windows, path = "launch_guard/windows.rs")]
#[cfg_attr(not(windows), path = "launch_guard/unsupported.rs")]
mod adapter;

pub(crate) use adapter::note;
use ardia_state::DataDir;
use ardia_state::persistence::{Limits, PersistError};
use ardia_telemetry::{Client, Consent, native_crash};
use serde_json::{Map, Value, json};

const START_FAILURE: &str = "start-failure.json";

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

fn written_ms(dir: &DataDir) -> Option<i64> {
    let written = dir
        .path(START_FAILURE)
        .ok()?
        .metadata()
        .ok()?
        .modified()
        .ok()?;
    let since_epoch = written
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since_epoch.as_millis()).ok()
}

fn send_start_failure(client: &Client, dir: &DataDir, consent: Option<&Consent>) -> bool {
    let Some(written) = written_ms(dir) else {
        return false;
    };
    if native_crash::start_failure_is_due(client, written, consent) {
        let record = match dir.read_json(START_FAILURE, Limits::DOCUMENT) {
            Ok(record) => record,
            Err(PersistError::Json(_)) => None,
            Err(problem) => {
                log::warn!("couldn't read the last failed start yet: {problem}");
                return false;
            }
        };
        if let Some(props) = record.as_ref().and_then(start_failure_props) {
            return native_crash::report_start_failure(client, written, &props, consent);
        }
    }
    if let Some(Err(problem)) = client.write_under_profile(|| dir.remove(START_FAILURE)) {
        log::warn!("couldn't clear the last failed start: {problem}");
    }
    false
}

pub(crate) fn report_start_failure(client: &Client) {
    if !adapter::RECORDS_FAILED_STARTS {
        return;
    }
    let dir = DataDir::new(client.data_dir());
    client.every(
        std::time::Duration::ZERO,
        Some(ardia_telemetry::HOUR),
        move || {
            if let Some(client) = ardia_telemetry::client() {
                send_start_failure(&client, &dir, crate::counted::token().as_ref());
            }
        },
    );
}

#[cfg(test)]
mod start_failure_tests {
    use super::*;
    use crate::telemetry::test_client::{Started, start_isolated};
    use ardia_telemetry::SharingSource;
    use std::time::{Duration, SystemTime};

    const BLOCKED: &str = "{\"kind\":\"library\",\"code\":4551,\"blockedByPolicy\":true}\n";

    pub(super) fn sharing_since_long_ago(sharing: bool) -> Started {
        let started = start_isolated(sharing);
        let since = Map::from_iter([("crashCursor".to_owned(), json!(1))]);
        started.client.save_fields(since);
        started
    }

    fn fail_a_start(started: &Started) -> DataDir {
        let dir = DataDir::new(started.client.data_dir());
        dir.write_atomic(START_FAILURE, BLOCKED.as_bytes()).unwrap();
        dir
    }

    fn date(dir: &DataDir, at: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(dir.path(START_FAILURE).unwrap())
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    pub(super) fn send(started: &Started, dir: &DataDir) -> bool {
        send_start_failure(
            &started.client,
            dir,
            ardia_telemetry::consent_now().as_ref(),
        )
    }

    pub(super) fn a_start_removes_the_record() -> bool {
        let started = sharing_since_long_ago(false);
        let dir = fail_a_start(&started);
        report_start_failure(&started.client);
        let (done, finished) = std::sync::mpsc::channel();
        started.client.every(Duration::ZERO, None, move || {
            let _ = done.send(());
        });
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
        !dir.exists(START_FAILURE)
    }

    #[test]
    fn a_failed_start_is_sent_once_only_while_sharing_is_on_and_removed_after() {
        for sharing in [true, false] {
            let started = sharing_since_long_ago(sharing);
            let dir = fail_a_start(&started);
            assert_eq!(send(&started, &dir), sharing);
            assert_eq!(dir.exists(START_FAILURE), sharing);
            assert!(!send(&started, &dir));
            assert!(!dir.exists(START_FAILURE));
        }
    }

    #[test]
    fn a_record_that_could_not_be_removed_never_reaches_a_later_sharing_period() {
        type Change = fn(&Client);
        let cases: [(bool, Change); 3] = [
            (true, |_| {}),
            (false, |client| {
                client.set_sharing(true, SharingSource::Settings, None)
            }),
            (true, |client| drop(client.replace_install_id())),
        ];
        for (at, (sharing, change)) in cases.into_iter().enumerate() {
            let mut started = sharing_since_long_ago(sharing);
            let stuck = fail_a_start(&started);
            assert!(stuck.fence().close(Duration::ZERO));
            assert_eq!(send(&started, &stuck), sharing);
            assert!(!send(&started, &stuck));
            assert!(stuck.exists(START_FAILURE));
            change(&started.client);
            started.restart();
            assert!(started.client.is_sharing());
            let dir = DataDir::new(started.client.data_dir());
            assert!(!send(&started, &dir), "case {at}");
            assert!(!dir.exists(START_FAILURE));
        }
    }

    #[test]
    fn a_record_stays_once_shutdown_has_ended_all_writes() {
        let started = sharing_since_long_ago(false);
        let dir = fail_a_start(&started);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        assert!(started.client.seal_by(deadline));
        assert!(!send(&started, &dir));
        assert!(dir.exists(START_FAILURE));
    }

    #[test]
    fn a_record_that_cannot_be_dated_is_dropped() {
        let started = start_isolated(true);
        let dir = fail_a_start(&started);
        assert!(!send(&started, &dir), "no known start of sharing");
        assert!(!dir.exists(START_FAILURE));
        let started = {
            drop(started);
            sharing_since_long_ago(true)
        };
        let dir = fail_a_start(&started);
        date(&dir, SystemTime::now() + Duration::from_secs(3600));
        assert!(!send(&started, &dir), "written in the future");
        assert!(!dir.exists(START_FAILURE));
    }

    #[test]
    fn only_the_kind_the_code_and_the_block_leave_the_record() {
        let started = sharing_since_long_ago(true);
        let dir = DataDir::new(started.client.data_dir());
        let mut written = SystemTime::now();
        let mut take = |record: &str| {
            dir.write_atomic(START_FAILURE, record.as_bytes()).unwrap();
            written -= Duration::from_secs(1);
            date(&dir, written);
            let sent = send(&started, &dir);
            let props = dir.read_json(START_FAILURE, Limits::DOCUMENT);
            let props = props.ok().flatten().as_ref().and_then(start_failure_props);
            assert_eq!(sent, props.is_some(), "{record}");
            assert_eq!(dir.exists(START_FAILURE), sent, "{record}");
            props.map(Value::Object)
        };
        assert_eq!(
            take(BLOCKED),
            Some(json!({"kind": "library", "code": 4551, "blocked_by_policy": true}))
        );
        assert_eq!(
            take(r#"{"kind":"refused","code":-2,"blockedByPolicy":false,"path":"C:\\Users\\Ann"}"#),
            Some(json!({"kind": "refused", "code": -2, "blocked_by_policy": false}))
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
