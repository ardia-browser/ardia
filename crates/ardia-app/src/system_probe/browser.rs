use crate::system_setup::{PlatformSystem, SystemCalls, confirmed_default};

pub fn app_version() -> Option<String> {
    None
}

pub fn is_default_browser() -> bool {
    PlatformSystem.is_default_browser()
}

pub fn make_default_browser(done: impl FnOnce() + Send + 'static) {
    if crate::system_probe::is_login_item_isolated() {
        log::info!("[system] a scratch instance leaves the default browser alone");
        return done();
    }
    let started = crate::counted::thread_under(
        "ardia-default-browser",
        crate::counted::token(),
        move || {
            if !PlatformSystem.set_default_browser() {
                confirmed_default(&PlatformSystem);
            }
            done();
        },
    );
    if let Err(problem) = started {
        log::warn!("[system] Ardia wasn't made the default browser: {problem}");
    }
}

#[test]
fn settings_is_offered_the_default_browser_and_login_item_on_linux_and_windows() {
    use crate::system_probe::*;

    let is_default = reprobe_default_browser();
    let probed = reprobe_login_item();
    assert!(default_browser_probed());
    assert!(login_item_probed());
    assert_eq!(
        cached_default_browser(|| {}),
        settings_can_change_system().then_some(is_default)
    );
    let (heard, answers) = std::sync::mpsc::channel();
    prewarm_default_browser_then(move |answer| heard.send(answer).unwrap());
    assert_eq!(
        answers.recv().ok(),
        settings_can_change_system().then_some(is_default)
    );
    if login_item_supported() {
        assert_eq!(cached_login_item(|| {}), Some(probed));
    } else {
        assert_eq!(cached_login_item(|| {}), None);
    }
}
