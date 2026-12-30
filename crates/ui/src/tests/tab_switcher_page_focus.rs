use gpui::TestAppContext;
use state::TabId;

use super::support::{
    Browser, SteppedClock, outlast_page_focus_wait, page_holds_focus, retry_frames,
    sleep_frames as frames,
};

fn focused_page(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://other.test/");
    let tab = browser.new_tab(cx, "https://focus.test/page");
    browser.host.set_native_views(
        tab.clone(),
        Some(engine::NativeViewHandle(
            std::ptr::NonNull::<u8>::dangling().as_ptr().cast(),
        )),
        None,
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
    outlast_page_focus_wait(cx);
    frames(&browser, cx, retry_frames());
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page has the keyboard"
    );
    (browser, tab)
}

#[gpui::test]
fn the_switcher_keeps_the_keys_until_the_pick_and_restores_pointer_routing(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let (browser, tab) = focused_page(cx);
    browser.keys(cx, "ctrl-tab");
    assert!(!cx.leaves_keys_to_pointer(browser.handle.into()));
    browser.keys(cx, "enter");
    frames(&browser, cx, 4);
    assert_ne!(browser.active(), tab);
    assert!(
        cx.leaves_keys_to_pointer(browser.handle.into()),
        "the browser root can scroll the ordinary page under the pointer again"
    );
}

#[gpui::test]
fn cancelling_the_switcher_gives_the_page_its_keyboard_back(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, tab) = focused_page(cx);
    browser.keys(cx, "ctrl-tab");
    assert!(
        !cx.leaves_keys_to_pointer(browser.handle.into()),
        "the outgoing page must not receive the next shortcut before the switcher paints"
    );
    crate::sidebar::motion_clock::advance(
        crate::sidebar::tab_switcher::SHOW_AFTER + std::time::Duration::from_millis(20),
    );
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "tab-switcher").is_some(),
        "the switcher shows"
    );
    assert!(
        !page_holds_focus(&browser, cx, &tab),
        "the switcher holds the keyboard while it's open"
    );
    assert!(!cx.leaves_keys_to_pointer(browser.handle.into()));
    browser.keys(cx, "ctrl-escape");
    frames(&browser, cx, 4);
    assert!(browser.bounds(cx, "tab-switcher").is_none(), "⌃Esc cancels");
    assert_eq!(browser.active(), tab, "no switch");
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page that had the keyboard gets it back"
    );
}

#[gpui::test]
fn a_page_that_gets_its_view_during_the_switcher_takes_the_keyboard_after_it(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://other.test/");
    let tab = browser.new_tab(cx, "https://focus.test/page");
    browser.redraw(cx);
    browser.settle_rows(cx);
    assert!(
        browser.view(cx, |view| view.waits_for_page_focus()),
        "the page has no view yet, so focus waits for it"
    );
    browser.keys(cx, "ctrl-tab");
    browser.host.set_native_views(
        tab.clone(),
        Some(engine::NativeViewHandle(
            std::ptr::NonNull::<u8>::dangling().as_ptr().cast(),
        )),
        None,
    );
    outlast_page_focus_wait(cx);
    frames(&browser, cx, retry_frames());
    let attached = browser.update(cx, |view, _, cx| {
        view.natives.focus_handle(&tab, cx).is_some()
    });
    assert!(
        attached,
        "the page's view attached while the switcher was open"
    );
    assert!(
        !page_holds_focus(&browser, cx, &tab),
        "the switcher holds the keyboard while it's open"
    );
    browser.keys(cx, "ctrl-escape");
    frames(&browser, cx, retry_frames());
    assert_eq!(browser.active(), tab, "no switch");
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page whose view arrived while the switcher waited gets the keyboard"
    );
}
