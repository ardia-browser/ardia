#[cfg_attr(windows, path = "launch_guard/windows.rs")]
#[cfg_attr(not(windows), path = "launch_guard/unsupported.rs")]
mod adapter;

pub(crate) use adapter::note;
use ardia_state::DataDir;
use ardia_state::persistence::Limits;
use ardia_telemetry::{Client, Consent};
use serde_json::{Map, Value, json};

const START_FAILURE: &str = "start-failure.json";

fn take_start_failure(dir: &DataDir) -> Option<Map<String, Value>> {
    let record = dir.read_json(START_FAILURE, Limits::DOCUMENT);
    match dir.remove(START_FAILURE) {
        Ok(true) => {}
        Ok(false) => return None,
        Err(problem) => {
            log::warn!("couldn't clear the last failed start, so it isn't sent: {problem}");
            return None;
        }
    }
    let record = record.ok()??;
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

fn send_start_failure(dir: &DataDir, consent: Option<&Consent>) -> bool {
    take_start_failure(dir)
        .is_some_and(|props| ardia_telemetry::capture_for("app_start_failed", props, consent))
}

pub(crate) fn report_start_failure(client: &Client) {
    let dir = DataDir::new(client.data_dir());
    let consent = crate::counted::token();
    client.every(std::time::Duration::ZERO, None, move || {
        send_start_failure(&dir, consent.as_ref());
    });
}

#[cfg(test)]
mod start_failure_tests {
    use super::*;

    const BLOCKED: &str = "{\"kind\":\"library\",\"code\":4551,\"blockedByPolicy\":true}\n";

    #[test]
    fn a_failed_start_is_sent_once_only_while_sharing_is_on_and_always_removed() {
        for sharing in [true, false] {
            let started = crate::telemetry::test_client::start_isolated(sharing);
            let dir = DataDir::new(started.client.data_dir());
            let consent = ardia_telemetry::consent_now();
            assert_eq!(consent.is_some(), sharing);
            assert!(!send_start_failure(&dir, consent.as_ref()));
            dir.write_atomic(START_FAILURE, BLOCKED.as_bytes()).unwrap();
            assert_eq!(send_start_failure(&dir, consent.as_ref()), sharing);
            assert!(!dir.exists(START_FAILURE));
            assert!(!send_start_failure(&dir, consent.as_ref()));
        }
    }

    #[test]
    fn a_failure_from_an_earlier_sharing_period_is_never_sent_in_the_next_one() {
        let started = crate::telemetry::test_client::start_isolated(true);
        let dir = DataDir::new(started.client.data_dir());
        let before = ardia_telemetry::consent_now();
        dir.write_atomic(START_FAILURE, BLOCKED.as_bytes()).unwrap();
        started.client.replace_install_id();
        assert!(!send_start_failure(&dir, before.as_ref()));
        assert!(!dir.exists(START_FAILURE));
    }

    #[test]
    fn only_the_kind_the_code_and_the_block_leave_the_record() {
        let folder = tempfile::tempdir().unwrap();
        let dir = DataDir::new(folder.path());
        let take = |record: &str| {
            dir.write_atomic(START_FAILURE, record.as_bytes()).unwrap();
            let taken = take_start_failure(&dir);
            assert!(!dir.exists(START_FAILURE), "{record}");
            taken.map(Value::Object)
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
