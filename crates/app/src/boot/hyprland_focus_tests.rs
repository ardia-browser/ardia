use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use gpui::{Bounds, point, px, size};
use ui::window::{WindowClass, WindowSpec, window_options};

use crate::cli::{BACKGROUND_ENV, CliOutcome, parse};

const OPENER: &str = "ARDIA_TEST_OPENS_WINDOWS";
const SIGNATURE: &str = "ardia-test";
const NEVER_ASKED_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hyprland {
    Lua,
    Hyprlang,
    BeforeMatchRules,
    Refusing,
}

impl Hyprland {
    fn takes(self, request: &str) -> bool {
        match self {
            Hyprland::Lua => request.starts_with("eval hl.window_rule("),
            Hyprland::Hyprlang => request.starts_with("keyword windowrule match:"),
            Hyprland::BeforeMatchRules => request.starts_with("keyword windowrulev2 "),
            Hyprland::Refusing => false,
        }
    }
}

fn keeps_unfocused(rule: &str, class: &str) -> bool {
    let class = format!("^{class}$");
    [
        format!("match = {{ class = \"{class}\" }}, no_initial_focus = true"),
        format!("match:class {class}, no_initial_focus on"),
        format!("noinitialfocus, class:{class}"),
    ]
    .iter()
    .any(|form| rule.contains(form))
}

struct Opened {
    classes: Vec<String>,
    asked: Vec<String>,
    taken: Vec<String>,
}

fn open_every_window(hyprland: Option<Hyprland>, background: bool, reload: bool) -> Opened {
    open_in_session(hyprland, background, reload, None)
}

fn open_in_session(
    hyprland: Option<Hyprland>,
    background: bool,
    reload: bool,
    flatpak_desktop: Option<&str>,
) -> Opened {
    let runtime = tempfile::tempdir().unwrap();
    let folder = runtime.path().join("hypr").join(SIGNATURE);
    std::fs::create_dir_all(&folder).unwrap();
    let requests = UnixListener::bind(folder.join(".socket.sock")).unwrap();
    let events = UnixListener::bind(folder.join(".socket2.sock")).unwrap();
    let (heard, asked) = mpsc::channel();
    let server = std::thread::spawn(move || {
        for connection in requests.incoming() {
            let mut connection = connection.unwrap();
            let mut buffer = [0; 4096];
            let length = connection.read(&mut buffer).unwrap();
            if length == 0 {
                break;
            }
            let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
            let takes = hyprland.is_some_and(|hyprland| hyprland.takes(&request));
            heard.send((request, takes)).unwrap();
            let answer = if takes { "ok" } else { "unknown request" };
            connection.write_all(answer.as_bytes()).unwrap();
        }
    });
    let test = concat!(module_path!(), "::the_window_opener");
    let mut opener = Command::new(std::env::current_exe().unwrap());
    opener
        .args([test.split_once("::").unwrap().1, "--exact", "--nocapture"])
        .env(OPENER, if background { "--background" } else { "" })
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env_remove(BACKGROUND_ENV)
        .env_remove("HYPRLAND_INSTANCE_SIGNATURE")
        .env_remove("FLATPAK_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    if hyprland.is_some() {
        opener.env("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE);
    }
    if let Some(desktop) = flatpak_desktop {
        opener
            .env("FLATPAK_ID", "dev.ardia.Ardia")
            .env("XDG_CURRENT_DESKTOP", desktop);
    }
    let mut child = opener.spawn().unwrap();
    let classes: Vec<String> = BufReader::new(child.stdout.as_mut().unwrap())
        .lines()
        .filter_map(|line| Some(line.unwrap().split_once("app_id=")?.1.to_owned()))
        .take(WindowClass::ALL.len())
        .collect();
    assert_eq!(classes.len(), WindowClass::ALL.len(), "{classes:?}");
    let mut all: Vec<(String, bool)> = asked.try_iter().collect();
    if reload {
        events.set_nonblocking(true).unwrap();
        let (mut subscriber, _) = events.accept().expect("Ardia watches for config reloads");
        subscriber
            .write_all(b"activewindow>>editor,notes\nconfigreloaded>>\n")
            .unwrap();
        all.push(asked.recv_timeout(NEVER_ASKED_TIMEOUT).unwrap());
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    drop(UnixStream::connect(folder.join(".socket.sock")).unwrap());
    server.join().unwrap();
    assert!(output.status.success(), "{output:?}");
    all.extend(asked.try_iter());
    Opened {
        classes,
        taken: all
            .iter()
            .filter(|(_, takes)| *takes)
            .map(|(request, _)| request.clone())
            .collect(),
        asked: all.into_iter().map(|(request, _)| request).collect(),
    }
}

fn normal_classes() -> Vec<String> {
    WindowClass::ALL.map(|class| class.name().to_owned()).into()
}

#[test]
fn the_window_opener() {
    let Some(flag) = std::env::var_os(OPENER) else {
        return;
    };
    let args = [OsString::from("ardia"), flag]
        .into_iter()
        .filter(|arg| !arg.is_empty());
    let CliOutcome::Run(config) = parse(args, &|_| None) else {
        panic!("expected a launch");
    };
    crate::boot::prepare_environment(&config);
    for class in WindowClass::ALL {
        let options = window_options(WindowSpec {
            bounds: Bounds::default(),
            class,
            title: "Ardia",
            lights: point(px(18.), px(23.)),
            min: size(px(500.), px(400.)),
            background: config.background,
            host_window: None,
            resizable: true,
            deep_color: false,
        });
        println!("\napp_id={}", options.app_id.unwrap());
    }
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}

#[test]
fn hyprland_is_told_not_to_focus_a_background_instances_windows_before_they_open() {
    for hyprland in [
        Hyprland::Lua,
        Hyprland::Hyprlang,
        Hyprland::BeforeMatchRules,
    ] {
        let opened = open_every_window(Some(hyprland), true, false);
        for class in &opened.classes {
            assert!(
                opened.taken.iter().any(|rule| keeps_unfocused(rule, class)),
                "{hyprland:?} Hyprland was never told to keep {class} unfocused: {:?}",
                opened.asked
            );
        }
        assert_eq!(opened.taken.len(), 1, "{:?}", opened.asked);
    }
}

#[test]
fn a_config_reload_asks_hyprland_for_the_rule_again() {
    let opened = open_every_window(Some(Hyprland::Lua), true, true);
    assert_eq!(opened.taken.len(), 2, "{:?}", opened.asked);
}

#[test]
fn a_background_window_keeps_its_own_class_when_hyprland_refuses_the_rule() {
    let opened = open_every_window(Some(Hyprland::Refusing), true, false);
    assert!(
        opened
            .classes
            .iter()
            .all(|class| class == "ardia-background"),
        "a person's own Hyprland rule needs a class only background windows have: {:?}",
        opened.classes
    );
}

#[test]
fn a_normal_instance_leaves_hyprland_and_its_window_classes_alone() {
    let opened = open_every_window(Some(Hyprland::Lua), false, false);
    assert_eq!(opened.classes, normal_classes());
    assert!(opened.asked.is_empty(), "{:?}", opened.asked);
}

#[test]
fn a_background_instance_outside_hyprland_keeps_the_packaged_window_classes() {
    let opened = open_every_window(None, true, false);
    assert_eq!(opened.classes, normal_classes());
    assert!(opened.asked.is_empty(), "{:?}", opened.asked);
}

#[test]
fn flatpak_uses_the_host_rule_even_without_a_signature_and_preserves_normal_ids() {
    for signature in [None, Some(Hyprland::Lua)] {
        for background in [false, true] {
            for desktop in ["GNOME", "custom:Hyprland"] {
                let opened = open_in_session(signature, background, false, Some(desktop));
                assert!(opened.asked.is_empty());
                let host_rule = background && (signature.is_some() || desktop == "custom:Hyprland");
                let expected = WindowClass::ALL.map(|class| {
                    if host_rule {
                        "ardia-background".to_owned()
                    } else {
                        class.app_id_in(Some("dev.ardia.Ardia"))
                    }
                });
                assert_eq!(opened.classes, expected);
            }
        }
    }
}
