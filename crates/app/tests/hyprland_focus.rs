#![cfg(unix)]

use std::ffi::OsString;
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SIGNATURE: &str = "ardia-test";
const LAUNCHES: &str = "ARDIA_TEST_LAUNCHES_INTO";
const STUCK: Duration = Duration::from_secs(60);

#[test]
fn the_background_launch() {
    let Some(data) = std::env::var_os(LAUNCHES) else {
        return;
    };
    let flags = [
        "ardia",
        "--background",
        "--no-onboarding",
        "--no-ipc",
        "--data-dir",
    ];
    app::run(flags.map(OsString::from).into_iter().chain([data]));
}

#[test]
fn a_background_launch_tells_hyprland_not_to_focus_it() {
    if std::env::consts::OS != "linux" {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("hypr").join(SIGNATURE);
    std::fs::create_dir_all(&folder).unwrap();
    let requests = UnixListener::bind(folder.join(".socket.sock")).unwrap();
    let _events = UnixListener::bind(folder.join(".socket2.sock")).unwrap();
    let (heard, asked) = mpsc::channel();
    std::thread::spawn(move || {
        for connection in requests.incoming() {
            let mut connection = connection.unwrap();
            let mut buffer = [0; 4096];
            let length = connection.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
            connection.write_all(b"ok").unwrap();
            heard.send(request).unwrap();
        }
    });
    let mut ardia = Command::new(std::env::current_exe().unwrap())
        .args(["the_background_launch", "--exact"])
        .env(LAUNCHES, root.path().join("data"))
        .env("HOME", root.path())
        .env("XDG_RUNTIME_DIR", root.path())
        .env("XDG_DATA_HOME", root.path().join("share"))
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove("FLATPAK_ID")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let rule = loop {
        if let Ok(request) = asked.recv_timeout(Duration::from_millis(50)) {
            break Some(request);
        }
        if ardia.try_wait().unwrap().is_some() || started.elapsed() > STUCK {
            break asked.try_recv().ok();
        }
    };
    let _ = ardia.kill();
    ardia.wait().unwrap();
    let rule = rule.expect("Hyprland was never told to keep a --background launch unfocused");
    assert!(
        rule.contains("^ardia-background$") && rule.contains("no_initial_focus"),
        "{rule}"
    );
}
