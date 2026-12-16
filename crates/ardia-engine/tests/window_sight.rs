#[cfg(unix)]
#[test]
fn a_full_screen_window_on_the_active_space_stays_seen_under_mission_control() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("ardia-window-sight-{}", std::process::id()));
    let built = std::process::Command::new("c++")
        .args(["-std=c++20", "-Wall", "-Werror", "-I"])
        .arg(manifest.join("src/macos/pip"))
        .arg(manifest.join("tests/window_sight.cc"))
        .arg("-o")
        .arg(&out)
        .output()
        .expect("c++ runs");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let ran = std::process::Command::new(&out)
        .output()
        .expect("test runs");
    let _ = std::fs::remove_file(&out);
    let printed = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{printed}");
    assert!(printed.contains("window-sight: ok"), "{printed}");
}
