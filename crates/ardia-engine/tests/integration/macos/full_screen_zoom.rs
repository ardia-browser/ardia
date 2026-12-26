#[test]
fn full_screen_zoom_starts_on_the_video_and_ends_fitted_to_the_display() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let scratch = std::env::temp_dir().join(format!(
        "ardia-full-screen-zoom-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&scratch).expect("scratch directory");
    let executable = scratch.join("full-screen-zoom");
    let built = std::process::Command::new("c++")
        .args(["-std=c++20", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(manifest.join("src/macos/full_screen"))
        .arg(manifest.join("tests/full_screen_zoom.cc"))
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("c++ runs");
    let ran = built
        .status
        .success()
        .then(|| std::process::Command::new(executable).output());
    std::fs::remove_dir_all(scratch).expect("remove scratch directory");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let ran = ran.expect("compiled test").expect("test runs");
    assert!(
        ran.status.success(),
        "{}{}",
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr)
    );
}
