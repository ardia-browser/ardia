#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ardia_engine_ipc::{EngineClient, EngineHost, EngineLaunch, HostConfig, SupervisorConfig};
use ardia_telemetry::{consent_now, counts, test_client};

const DEADLINE: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_millis(5);

#[test]
fn reference_engine_child() {
    common::serve_when_launched_as_the_engine();
}

fn config(max_consecutive_restarts: u32) -> HostConfig {
    HostConfig {
        supervisor: SupervisorConfig {
            heartbeat_interval_ms: 20,
            hang_timeout_ms: 500,
            startup_timeout_ms: 5_000,
            shutdown_grace_ms: 500,
            backoff_base_ms: 10,
            backoff_max_ms: 50,
            stable_after_ms: 60_000,
            max_consecutive_restarts,
        },
        ..HostConfig::default()
    }
}

fn start(launch: EngineLaunch, max_consecutive_restarts: u32) -> (EngineHost, EngineClient) {
    let started = EngineHost::start(launch, config(max_consecutive_restarts));
    assert!(started.is_ok(), "{:?}", started.as_ref().err());
    let Ok(running) = started else {
        unreachable!("checked above")
    };
    running
}

fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let begin = Instant::now();
    while begin.elapsed() < DEADLINE {
        if done() {
            return true;
        }
        std::thread::sleep(SETTLE);
    }
    false
}

fn replaced(host: &EngineHost, signal: libc::c_int) -> bool {
    let old = host.engine_pid();
    let sent = old
        .and_then(|pid| libc::pid_t::try_from(pid).ok())
        .is_some_and(|pid| unsafe { libc::kill(pid, signal) } == 0);
    sent && wait_until(|| host.engine_pid().is_some_and(|pid| Some(pid) != old))
}

fn counted() -> BTreeMap<String, u64> {
    counts::take(consent_now().as_ref())
        .into_iter()
        .filter(|(field, _)| field.starts_with("engine_process_"))
        .filter_map(|(field, count)| Some((field, count.as_u64()?)))
        .collect()
}

fn expected(fields: &[(&str, u64)]) -> BTreeMap<String, u64> {
    fields
        .iter()
        .map(|&(field, count)| (field.to_owned(), count))
        .collect()
}

#[test]
fn a_frozen_engine_and_a_killed_one_are_counted_apart() {
    let _telemetry = test_client::start_isolated(true);
    let (host, _client) = start(common::engine_launch(), 4);
    assert!(
        wait_until(|| host.engine_pid().is_some()),
        "the engine child never started"
    );
    assert!(replaced(&host, libc::SIGKILL), "no engine after the crash");
    assert!(replaced(&host, libc::SIGSTOP), "no engine after the hang");
    host.shutdown();
    let mut counted = counted();
    let restarts = counted.remove("engine_process_restarts");
    let hung = counted.remove("engine_process_hangs").unwrap_or(0)
        + counted
            .remove("engine_process_startup_timeouts")
            .unwrap_or(0);
    assert_eq!(hung, 1);
    assert_eq!(restarts, Some(2));
    assert_eq!(counted, expected(&[("engine_process_crashes", 1)]));
}

#[test]
fn an_engine_that_cannot_start_is_counted_until_the_app_gives_up() {
    let _telemetry = test_client::start_isolated(true);
    let (host, _client) = start(EngineLaunch::new("/nonexistent/ardia-engine"), 1);
    assert!(wait_until(|| host.total_restarts() == 2));
    host.shutdown();
    assert_eq!(
        counted(),
        expected(&[
            ("engine_process_restarts", 1),
            ("engine_process_restarts_given_up", 1),
            ("engine_process_spawn_failures", 2),
        ])
    );
}

#[test]
fn nothing_is_counted_while_sharing_is_off() {
    let telemetry = test_client::start_isolated(false);
    let (host, _client) = start(EngineLaunch::new("/nonexistent/ardia-engine"), 1);
    assert!(wait_until(|| host.total_restarts() == 2));
    host.shutdown();
    telemetry
        .client
        .set_sharing(true, ardia_telemetry::SharingSource::Settings, None);
    assert!(consent_now().is_some());
    assert_eq!(counted(), BTreeMap::new());
}
