use gpui::{AnyWindowHandle, KeyDownEvent, Keystroke, TestAppContext, VisualTestContext};
use state::Action;
use state::platform::Platform;
use state::shortcuts::Shortcut;

use super::support::Browser;
use crate::little_search::LittleSearchView;
use crate::mock::HostCall;

fn bar(cx: &mut TestAppContext, platform: Platform) -> (Browser, AnyWindowHandle) {
    let browser = Browser::open_on(cx, platform);
    for (id, glyphs) in [("searchWithLittleArdia", "⌥⌘K"), ("openSettings", "⌘,")] {
        let shortcut = Shortcut::parse_glyphs(glyphs);
        let id = id.to_owned();
        browser.act(cx, Action::SetShortcut { id, shortcut });
    }
    let bar = cx
        .update(|cx| crate::little_search::open(browser.host.clone(), true, cx))
        .expect("the search bar opens");
    cx.run_until_parked();
    browser.host.take_calls();
    (browser, bar)
}

fn press(cx: &mut TestAppContext, bar: AnyWindowHandle, keys: &'static str, is_held: bool) {
    let event = KeyDownEvent {
        keystroke: Keystroke::parse(keys).expect("keys"),
        is_held,
        prefer_character_input: false,
    };
    bar.update(cx, |_, window, cx| {
        window.dispatch_event(gpui::PlatformInput::KeyDown(event), cx);
    })
    .expect("the bar is open");
    cx.run_until_parked();
}

fn ran(browser: &Browser) -> Vec<String> {
    let calls = browser.host.take_calls().into_iter();
    calls
        .filter_map(|call| match call {
            HostCall::AppCommand { window, command } => {
                assert_eq!(window.as_str(), crate::little_search::WINDOW_ID);
                Some(command)
            }
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_search_bar_hands_its_own_shortcut_to_the_app(cx: &mut TestAppContext) {
    for platform in [Platform::Linux, Platform::Windows] {
        let (browser, bar) = bar(cx, platform);
        press(cx, bar, "ctrl-alt-k", false);
        assert_eq!(ran(&browser), ["searchWithLittleArdia"], "{platform:?}");
    }
}

#[gpui::test]
fn a_held_shortcut_leaves_the_search_bar_open(cx: &mut TestAppContext) {
    let (browser, bar) = bar(cx, Platform::Linux);
    for _ in 0..3 {
        press(cx, bar, "ctrl-alt-k", true);
    }
    assert_eq!(ran(&browser), [""; 0], "the keys that opened it repeat");
    press(cx, bar, "ctrl-alt-k", false);
    assert_eq!(ran(&browser), ["searchWithLittleArdia"], "a new press");
}

#[gpui::test]
fn a_repeat_that_arrives_as_a_new_press_leaves_the_search_bar_open(cx: &mut TestAppContext) {
    let (browser, bar) = bar(cx, Platform::Linux);
    gpui::note_key_repeats(true);
    gpui::dispatch_native_key(gpui::NativeRepeat::Yes, Vec::new(), || {
        press(cx, bar, "ctrl-alt-k", false);
    });
    assert_eq!(ran(&browser), [""; 0], "fcitx5 repeats keys this way");
    gpui::note_key_repeats(false);
    press(cx, bar, "ctrl-alt-k", false);
    assert_eq!(ran(&browser), ["searchWithLittleArdia"], "a new press");
}

#[gpui::test]
fn no_other_shortcut_runs_in_the_search_bar(cx: &mut TestAppContext) {
    let (browser, bar) = bar(cx, Platform::Linux);
    for keys in ["ctrl-,", "ctrl-t", "ctrl-n", "k"] {
        press(cx, bar, keys, false);
        assert_eq!(ran(&browser), [""; 0], "{keys}");
    }
}

#[gpui::test]
fn control_j_and_k_walk_the_search_bar_suggestions(cx: &mut TestAppContext) {
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        let (browser, bar) = bar(cx, platform);
        for index in 0..3 {
            browser.new_tab(cx, &format!("https://sample-{index}.example/"));
        }
        let mut visual = VisualTestContext::from_window(bar, cx);
        visual.simulate_input("sample");
        visual.run_until_parked();
        let view = bar.downcast::<LittleSearchView>().expect("the search bar");
        let selected = |cx: &mut TestAppContext| {
            view.read_with(cx, |view, _| view.panel().selected_index())
                .expect("the bar is open")
        };
        let first = selected(cx);
        for (keys, expected) in [("ctrl-j", first + 1), ("ctrl-k", first)] {
            press(cx, bar, keys, false);
            assert_eq!(selected(cx), expected, "{platform:?} {keys}");
        }
    }
}
