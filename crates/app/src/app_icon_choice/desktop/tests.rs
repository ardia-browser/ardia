use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{WindowIcon, load, note, saved_by, taskbar, wanted};
use crate::app_icon_choice::{current, set};

fn launch_in(dir: &std::path::Path) {
    let (loaded, wait) = std::sync::mpsc::channel();
    load(Some(dir.to_owned()), move |_| loaded.send(()).unwrap());
    wait.recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
}

fn saved_in(dir: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join(super::CHOICE_FILE)).unwrap()).unwrap()
}

#[test]
fn a_pick_is_checked_at_once_saved_and_read_back_on_the_next_launch() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    assert_eq!(current(), "default");

    set("midnight", true);
    set("plum-flat", true);
    assert_eq!(current(), "plum-flat");
    let settle_by = std::time::Instant::now() + std::time::Duration::from_secs(10);
    assert_eq!(saved_by(settle_by), state::settled::Settled::DONE);
    assert_eq!(
        saved_in(data.path()),
        serde_json::json!({ "icon": "plum-flat" })
    );

    super::forget();
    assert_eq!(current(), "default");
    launch_in(data.path());
    assert_eq!(current(), "plum-flat");

    set("not-an-icon", true);
    assert_eq!(current(), "plum-flat");
    assert!(WindowIcon::Picked("default").source().is_none());
    let icon = super::window_icon(&WindowIcon::Picked("plum-flat").source().unwrap());
    assert_eq!((icon.width(), icon.height()), (128, 128));
}

#[test]
fn a_save_held_at_its_rename_keeps_saved_by_waiting_until_it_lands() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    let (reached, resume) = state::persistence::pause_next_rename_in(data.path());
    set("ocean", true);
    reached
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the icon save reached its rename");
    let staged = std::fs::read_dir(data.path())
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".app-icon.json.")
        });
    assert!(staged, "the held write is the icon's");
    let held = saved_by(std::time::Instant::now() + std::time::Duration::from_millis(50));
    assert!(!held.finished);
    assert!(!data.path().join(super::CHOICE_FILE).exists());

    resume.send(()).unwrap();
    let settle_by = std::time::Instant::now() + std::time::Duration::from_secs(10);
    assert_eq!(saved_by(settle_by), state::settled::Settled::DONE);
    assert_eq!(
        saved_in(data.path()),
        serde_json::json!({ "icon": "ocean" })
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    Saved,
    Refused,
    Crashed,
}

#[derive(Clone, Copy, Debug)]
struct Pick {
    ends: Ends,
    next_comes_meanwhile: bool,
}

const PICKS: [&str; 3] = ["ocean", "midnight", "noir"];

fn pick_in_turn(
    picks: &Arc<[Pick]>,
    at: usize,
    writes: &Arc<super::Writes>,
    ended: &Arc<AtomicUsize>,
) {
    let pick = picks[at];
    let (later, kept, counted) = (Arc::clone(picks), Arc::clone(writes), Arc::clone(ended));
    *super::held(&writes.after_write) = Some(Box::new(move || {
        counted.store(at + 1, Ordering::Relaxed);
        if pick.next_comes_meanwhile {
            pick_in_turn(&later, at + 1, &kept, &counted);
        }
        if pick.ends == Ends::Crashed {
            std::panic::resume_unwind(Box::new("told to crash"));
        }
        pick.ends == Ends::Saved
    }));
    assert!(super::save(PICKS[at]));
}

fn every_order_of_picks() -> Vec<Vec<Pick>> {
    let longer = |before: &[Vec<Pick>], arrivals: &[bool]| {
        let mut orders = Vec::new();
        for order in before {
            for ends in [Ends::Saved, Ends::Refused, Ends::Crashed] {
                for &next_comes_meanwhile in arrivals {
                    let pick = Pick {
                        ends,
                        next_comes_meanwhile,
                    };
                    orders.push([order.as_slice(), &[pick]].concat());
                }
            }
        }
        orders
    };
    let mut before = vec![Vec::new()];
    let mut all = Vec::new();
    for _ in PICKS {
        all.extend(longer(&before, &[false]));
        before = longer(&before, &[true, false]);
    }
    all
}

#[test]
fn every_order_of_three_picks_that_save_fail_or_crash_ends_and_never_holds_up_a_quit() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    let writes = super::STORE.with(|store| Arc::clone(&store.writes));
    let orders = every_order_of_picks();
    assert_eq!(orders.len(), 3 + 6 * 3 + 6 * 6 * 3);
    for picks in orders {
        let picks: Arc<[Pick]> = picks.into();
        let ended = Arc::new(AtomicUsize::new(0));
        let mut at = 0;
        while at < picks.len() {
            pick_in_turn(&picks, at, &writes, &ended);
            let quit = saved_by(std::time::Instant::now() + std::time::Duration::from_secs(10));
            assert!(quit.finished, "a quit waits: {picks:?}");
            let last = ended.load(Ordering::Relaxed);
            assert!(last > at, "a pick wasn't saved: {picks:?}");
            assert_eq!(quit.succeeded, picks[last - 1].ends == Ends::Saved);
            assert_eq!(
                saved_in(data.path()),
                serde_json::json!({ "icon": PICKS[last - 1] })
            );
            at = last;
        }
    }
}

#[test]
fn the_window_icon_is_prepared_off_the_ui_thread_and_skipped_once_the_desktop_refuses_it() {
    use super::Step;
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    assert!(matches!(super::next_step(wanted()), Step::Nothing));
    assert_eq!(note(), None);

    set("noir-flat", true);
    assert!(matches!(
        super::next_step(wanted()),
        Step::Prepare(WindowIcon::Picked("noir-flat"))
    ));
    let (ready, wait) = std::sync::mpsc::channel();
    super::prepare(WindowIcon::Picked("noir-flat"), move || {
        ready.send(()).unwrap()
    });
    assert!(matches!(
        super::next_step(wanted()),
        Step::Nothing | Step::Apply(_)
    ));
    wait.recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    match super::next_step(wanted()) {
        Step::Apply(Some(icon)) => {
            assert_eq!((icon.image.width(), icon.image.height()), (128, 128));
            assert_eq!(
                icon.taskbar,
                ::platform::OsKind::current()
                    .is_windows()
                    .then(|| data.path().join(taskbar::file_name("noir-flat")))
            );
        }
        other => panic!("the prepared icon applies, not {other:?}"),
    }
    assert!(!super::record(wanted(), Some(true)));
    assert!(matches!(super::next_step(wanted()), Step::Nothing));
    assert_eq!(note(), None);

    set("default", true);
    assert!(matches!(super::next_step(wanted()), Step::Apply(None)));
    assert!(super::record(wanted(), Some(false)));
    assert_eq!(
        note(),
        Some("Ardia can't change its window icon on this desktop yet.")
    );
    set("mono-flat", true);
    assert!(matches!(super::next_step(wanted()), Step::Nothing));
}

#[test]
fn a_taskbar_icon_that_failed_to_save_is_written_again_the_next_time_it_is_picked() {
    use super::{PreparedIcon, Step};
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    let image = Arc::new(image::RgbaImage::new(4, 4));
    set("daylight", true);
    super::hold_prepared(
        "daylight",
        PreparedIcon {
            image: Arc::clone(&image),
            taskbar: None,
            taskbar_failed: true,
        },
    );
    match super::next_step(wanted()) {
        Step::Apply(Some(icon)) => assert!(icon.taskbar.is_none()),
        other => panic!("the window icon still applies at once, not {other:?}"),
    }
    assert!(!super::record(wanted(), Some(true)));
    assert!(matches!(super::next_step(wanted()), Step::Nothing));

    set("default", true);
    assert!(matches!(super::next_step(wanted()), Step::Apply(None)));
    assert!(!super::record(wanted(), Some(true)));
    set("daylight", true);
    assert!(
        matches!(
            super::next_step(wanted()),
            Step::Prepare(WindowIcon::Picked("daylight"))
        ),
        "picking it again retries the taskbar file"
    );

    super::hold_prepared(
        "midnight-flat",
        PreparedIcon {
            image,
            taskbar: None,
            taskbar_failed: false,
        },
    );
    set("midnight-flat", true);
    assert!(matches!(super::next_step(wanted()), Step::Apply(Some(_))));
    set("default", true);
    assert!(!super::record(wanted(), Some(true)));
    set("midnight-flat", true);
    assert!(
        matches!(super::next_step(wanted()), Step::Apply(Some(_))),
        "a complete icon stays prepared"
    );
}

#[test]
fn a_picked_icon_is_saved_as_a_taskbar_icon_file_beside_the_choice() {
    let data = tempfile::tempdir().unwrap();
    let dir = state::persistence::DataDir::new(data.path());
    let source = WindowIcon::Picked("ocean").source().unwrap();
    let file = taskbar::write(&dir, "ocean", &source).unwrap();
    assert_eq!(file, data.path().join("app-icon-ocean.ico"));
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..4], &[0, 0, 1, 0]);
    assert!(WindowIcon::Picked("default").source().is_none());
    assert!(!data.path().join("app-icon-default.ico").exists());
}

fn tint(color: theme::ProfileColor, dark: bool) -> WindowIcon {
    WindowIcon::Tint(theme::winter_icon::WinterIconThemeKey::from_rgba(
        color.spec().swatch,
        dark,
    ))
}

#[test]
fn the_default_window_icon_follows_the_profile_until_disabled_or_replaced() {
    use crate::app_icon_theme::sync_theme;
    use theme::ProfileColor;

    let _scope = crate::control_scope::ControlScope::isolated();
    let green = ProfileColor::Green;
    let tinted = ::platform::OsKind::current().is_windows();
    sync_theme(Some((green.spec().swatch, true)), || false);
    assert_eq!(wanted(), tinted.then(|| tint(green, true)));
    set("plum-flat", true);
    assert_eq!(wanted(), Some(WindowIcon::Picked("plum-flat")));
    sync_theme(Some((green.spec().swatch, false)), || false);
    assert_eq!(wanted(), Some(WindowIcon::Picked("plum-flat")));
    set("default", true);
    assert_eq!(wanted(), tinted.then(|| tint(green, false)));
    sync_theme(None, || false);
    assert_eq!(wanted(), None);
}

#[test]
fn changing_tint_reuses_two_files_and_matches_the_window_to_the_taskbar() {
    use super::Step;
    use theme::ProfileColor;

    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    launch_in(data.path());
    let mut previous = None;
    for (key, slot) in [
        (tint(ProfileColor::Green, false), "tint-a"),
        (tint(ProfileColor::Green, true), "tint-b"),
        (tint(ProfileColor::Plum, true), "tint-a"),
    ] {
        let request = Some(key);
        assert!(matches!(super::next_step(request), Step::Prepare(k) if k == key));
        let (ready, wait) = std::sync::mpsc::channel();
        super::prepare(key, move || ready.send(()).unwrap());
        wait.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let Step::Apply(Some(icon)) = super::next_step(request) else {
            panic!("expected prepared icon for {key:?}");
        };
        assert_eq!(icon.image.dimensions(), (128, 128));
        assert_ne!(previous.as_ref(), Some(&icon.image));
        if ::platform::OsKind::current().is_windows() {
            let file = icon.taskbar.unwrap();
            assert_eq!(file, data.path().join(taskbar::file_name(slot)));
            let largest = image::load_from_memory_with_format(
                &std::fs::read(file).unwrap(),
                image::ImageFormat::Ico,
            )
            .unwrap()
            .to_rgba8();
            assert_eq!(largest.dimensions(), (256, 256));
            assert_eq!(super::window_icon(&largest), icon.image);
        }
        previous = Some(icon.image);
        assert!(!super::record(request, Some(true)));
        assert!(matches!(super::next_step(request), Step::Nothing));
    }
    assert!(matches!(super::next_step(None), Step::Apply(None)));
    assert!(!super::record(None, Some(true)));
    assert!(matches!(super::next_step(None), Step::Nothing));
}

#[test]
fn switching_profiles_during_render_only_applies_the_requested_tint() {
    use super::{Preparation, STORE, Step};
    use theme::ProfileColor;

    let _scope = crate::control_scope::ControlScope::isolated();
    let first = tint(ProfileColor::Green, false);
    let next = tint(ProfileColor::Plum, true);
    let other = WindowIcon::Picked("ocean");
    for request in [None, Some(first), Some(next), Some(other)] {
        for rendered in [false, true] {
            STORE.with(|store| {
                store.prepared.insert(first.slot(), Preparation::Pending);
            });
            match super::next_step(request) {
                Step::Prepare(key) => {
                    assert_eq!(key, other);
                    assert_eq!(request, Some(other));
                }
                Step::Nothing => assert_ne!(request, Some(other)),
                Step::Apply(_) => panic!("a pending tint cannot apply"),
            }
            STORE.with(|store| {
                let icon = rendered.then(|| super::PreparedIcon {
                    image: Arc::new(image::RgbaImage::new(4, 4)),
                    taskbar: None,
                    taskbar_failed: false,
                });
                store
                    .prepared
                    .insert(first.slot(), Preparation::Complete(first, icon));
            });
            match super::next_step(request) {
                Step::Nothing => assert_eq!(request, None),
                Step::Prepare(key) => {
                    assert_ne!(key, first);
                    assert_eq!(Some(key), request);
                }
                Step::Apply(icon) => {
                    assert_eq!(request, Some(first));
                    assert_eq!(icon.is_some(), rendered);
                }
            }
        }
    }
}

#[test]
fn windows_shortcut_matching_and_default_icon_resolution_cover_all_install_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("Ardia.exe");
    std::fs::write(&exe, b"exe").unwrap();
    assert_eq!(taskbar::default_icon_for(&exe), exe);

    let bundled = dir.path().join("Ardia.ico");
    std::fs::write(&bundled, b"ico").unwrap();
    assert_eq!(taskbar::default_icon_for(&exe), bundled);

    assert!(taskbar::same_path_icase(
        r"\\?\C:\Users\Me\AppData\Local\Ardia\app-icon-midnight-flat.ico",
        r"c:/users/me/appdata/local/ardia/app-icon-midnight-flat.ico"
    ));
    assert!(!taskbar::same_path_icase(
        r"C:\Ardia\Ardia.ico",
        r"C:\Ardia\app-icon-midnight-flat.ico"
    ));

    let expected_exe = std::path::Path::new(r"C:\Users\Me\AppData\Local\Programs\Ardia\Ardia.exe");
    assert!(taskbar::shortcut_matches(
        Some("ardia.browser"),
        None,
        "Ardia.Browser",
        expected_exe
    ));
    assert!(!taskbar::shortcut_matches(
        Some("Other.Browser"),
        Some(expected_exe),
        "Ardia.Browser",
        expected_exe
    ));
    assert!(taskbar::shortcut_matches(
        None,
        Some(std::path::Path::new(
            r"c:\users\me\appdata\local\programs\ardia\ardia.exe"
        )),
        "Ardia.Browser",
        expected_exe
    ));
    assert!(!taskbar::shortcut_matches(
        None,
        Some(std::path::Path::new(r"C:\Other\Other.exe")),
        "Ardia.Browser",
        expected_exe
    ));

    let dirs = taskbar::shortcut_dirs_from(
        Some(std::path::PathBuf::from("programs")),
        Some(std::path::PathBuf::from("roaming")),
        Some(std::path::PathBuf::from("desktop")),
    );
    assert_eq!(dirs.len(), 3);
    assert_eq!(dirs[0], std::path::PathBuf::from("programs"));
    assert_eq!(
        dirs[1],
        std::path::PathBuf::from("roaming")
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar")
    );
    assert_eq!(dirs[2], std::path::PathBuf::from("desktop"));
}
