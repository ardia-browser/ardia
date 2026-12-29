#![cfg(all(unix, not(target_vendor = "apple")))]

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_app::{AppCoordinator, CoordinatorConfig};
use ardia_engine::MockBrowserEngine;
use ardia_state::ids::IdGen;
use ardia_state::persistence::session::{LoadOptions, SessionData};
use ardia_state::{BrowserState, BrowserStore};

const NAME: &str = "a_battery_that_never_answers_is_warned_about";
const BEHIND_THE_SILENT_BATTERY: &str = "ARDIA_TEST_BEHIND_A_SILENT_BATTERY";
const GIVE_UP: Duration = Duration::from_secs(180);

#[test]
#[ignore = "@mantrakp04 until 2027-06-30: opt-in, it waits a real minute behind a silent battery and needs unprivileged user namespaces, cargo test -p ardia-app --test silent_battery -- --ignored, #18819"]
fn a_battery_that_never_answers_is_warned_about() {
    if std::env::var_os(BEHIND_THE_SILENT_BATTERY).is_none() {
        run_again_behind_a_silent_battery();
        return;
    }
    let started = ardia_telemetry::test_client::start_isolated(true);
    let data = tempfile::tempdir().expect("data dir");
    let session = SessionData::fresh(LoadOptions::default());
    let app = AppCoordinator::new(
        Arc::new(BrowserStore::in_memory(
            BrowserState::from_session(session, ardia_state::store::now_ms()),
            IdGen::with_launch("silent-battery"),
        )),
        Arc::new(MockBrowserEngine::started()),
        CoordinatorConfig {
            scratch: true,
            data_dir: Some(data.path().to_path_buf()),
            ..CoordinatorConfig::default()
        },
    );
    app.set_waker(|| {});
    app.start();
    let asked = Instant::now();
    loop {
        assert!(started.client.persist_now(GIVE_UP));
        let days = std::fs::read_dir(started.folder().join("Telemetry/local"));
        let warning = days
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|day| std::fs::read_to_string(day.path()).ok())
            .find_map(|lines| {
                lines
                    .lines()
                    .find(|line| line.contains("A battery read hasn't returned"))
                    .map(serde_json::from_str::<serde_json::Value>)
            });
        if let Some(warning) = warning {
            let warning = warning.expect("a local telemetry line");
            assert_eq!(warning["sent"], true, "the warning wasn't sent: {warning}");
            return;
        }
        app.pump();
        assert!(
            asked.elapsed() < GIVE_UP,
            "no warning for a battery that never answers"
        );
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn run_again_behind_a_silent_battery() {
    let supplies = tempfile::tempdir().expect("tempdir");
    let battery = supplies.path().join("BAT0");
    std::fs::create_dir(&battery).expect("battery folder");
    let kind = std::ffi::CString::new(battery.join("type").as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(kind.as_ptr(), 0o600) }, 0);
    let home = tempfile::tempdir().expect("home");
    let status = Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
        .arg("mount --bind \"$0\" /sys/class/power_supply && exec \"$@\"")
        .arg(supplies.path())
        .arg(std::env::current_exe().expect("this test binary"))
        .args(["--exact", NAME, "--ignored", "--nocapture"])
        .env(BEHIND_THE_SILENT_BATTERY, "1")
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_RUNTIME_DIR")
        .status()
        .expect("unshare runs");
    assert!(
        status.success(),
        "the run behind the silent battery failed: {status}"
    );
}
