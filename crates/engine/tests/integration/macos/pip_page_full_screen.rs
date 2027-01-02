#[test]
fn a_page_in_full_screen_stays_shown_to_chrome_while_its_window_is_out_of_sight() {
    let ran =
        super::pip_harness::build_and_run("pip-page-full-screen", "pip_page_full_screen.mm", &[]);
    let printed = String::from_utf8_lossy(&ran.stdout);
    assert!(printed.contains("0 failed"), "{printed}");
}
