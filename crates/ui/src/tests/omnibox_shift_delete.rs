use gpui::{ClipboardItem, TestAppContext};
use state::Action;
use state::platform::Platform;

use super::support::{Browser, OpenWindow};

const VISITED: [&str; 3] = [
    "https://alpha.example/",
    "https://alpha.example/one",
    "https://alpha.example/two",
];

fn searching(cx: &mut TestAppContext, platform: Platform) -> Browser {
    let browser = Browser::open_on(cx, platform);
    cx.update(|cx| crate::keybindings::bind_for(platform, cx));
    for url in VISITED {
        browser.act(
            cx,
            Action::RecordVisit {
                profile: browser.profile(),
                url: url.into(),
                title: "Alpha".into(),
                favicon: None,
            },
        );
    }
    browser.keys(cx, "cmd-l");
    browser.typed(cx, "alpha");
    cx.write_to_clipboard(ClipboardItem::new_string("clip".to_owned()));
    browser
}

fn visited(browser: &Browser) -> usize {
    let state = browser.state();
    let history = state.history_of(&browser.profile()).expect("history");
    history
        .entries()
        .filter(|entry| VISITED.contains(&entry.url.as_str()))
        .count()
}

fn field(browser: &Browser, cx: &mut TestAppContext) -> String {
    browser.view(cx, |view| view.panel.typed().to_owned())
}

fn clipboard(cx: &mut TestAppContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
fn shift_delete_removes_an_arrowed_suggestion(cx: &mut TestAppContext) {
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        let browser = searching(cx, platform);
        assert_eq!(visited(&browser), VISITED.len(), "{platform:?}");
        let removable = browser.view(cx, |view| {
            view.panel
                .result
                .items
                .iter()
                .skip(1)
                .position(|row| crate::omnibox::labels::removable_url(Some(row)).is_some())
        });
        let steps = removable.expect("a visited row below the first") + 1;
        for _ in 0..steps {
            browser.keys(cx, "down");
        }
        browser.keys(cx, "shift-delete");
        assert_eq!(visited(&browser), VISITED.len() - 1, "{platform:?}");
        assert_eq!(clipboard(cx).as_deref(), Some("clip"), "{platform:?}");
    }
}

#[gpui::test]
fn shift_delete_cuts_selected_text_and_keeps_the_suggestion(cx: &mut TestAppContext) {
    for platform in [Platform::Linux, Platform::Windows] {
        let browser = searching(cx, platform);
        browser.keys(cx, "cmd-a shift-delete");
        assert_eq!(field(&browser, cx), "", "{platform:?}");
        assert_eq!(visited(&browser), VISITED.len(), "{platform:?}");
        let cut = clipboard(cx).expect("the cut text");
        assert!(cut.starts_with("alpha"), "{platform:?}: {cut}");
    }
}

fn shift_delete(browser: &Browser, cx: &mut TestAppContext, repeats: bool) {
    let mut visual = browser.visual(cx);
    gpui::note_key_repeats(repeats);
    visual.simulate_event(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("shift-delete").expect("the chord"),
        is_held: repeats,
        prefer_character_input: false,
    });
    visual.run_until_parked();
}

#[gpui::test]
fn holding_shift_delete_after_a_cut_never_removes_a_suggestion(cx: &mut TestAppContext) {
    for platform in [Platform::Linux, Platform::Windows] {
        let browser = searching(cx, platform);
        browser.keys(cx, "cmd-a");
        browser.typed(cx, "https://alpha.example/one");
        browser.keys(cx, "shift-left shift-left shift-left");
        shift_delete(&browser, cx, false);
        assert_eq!(clipboard(cx).as_deref(), Some("one"), "{platform:?}");
        for _ in 0..5 {
            shift_delete(&browser, cx, true);
        }
        assert_eq!(visited(&browser), VISITED.len(), "{platform:?}");
        assert_eq!(
            field(&browser, cx),
            "https://alpha.example/",
            "{platform:?}"
        );
        shift_delete(&browser, cx, false);
        assert_eq!(
            visited(&browser),
            VISITED.len() - 1,
            "{platform:?}: a new press removes the highlighted one"
        );
    }
}

#[gpui::test]
fn a_hold_that_cut_in_one_window_removes_nothing_in_the_next(cx: &mut TestAppContext) {
    for platform in [Platform::Linux, Platform::Windows] {
        let first = searching(cx, platform);
        first.keys(cx, "cmd-a");
        shift_delete(&first, cx, false);
        assert_eq!(field(&first, cx), "", "{platform:?}");
        let next = searching(cx, platform);
        for _ in 0..3 {
            shift_delete(&next, cx, true);
        }
        assert_eq!(visited(&next), VISITED.len(), "{platform:?}");
        shift_delete(&next, cx, false);
        assert_eq!(
            visited(&next),
            VISITED.len() - 1,
            "{platform:?}: a new press does"
        );
    }
}

#[gpui::test]
fn a_refused_clipboard_keeps_the_text_and_the_suggestion(cx: &mut TestAppContext) {
    const ADDRESS: &str = "https://alpha.example/one";
    for platform in [Platform::Linux, Platform::Windows] {
        let browser = searching(cx, platform);
        browser.keys(cx, "cmd-a");
        browser.typed(cx, ADDRESS);
        browser.keys(cx, "shift-left shift-left shift-left");
        cx.simulate_clipboard_refusing_writes(true);
        browser.keys(cx, "cmd-x");
        assert_eq!(field(&browser, cx), ADDRESS, "{platform:?}: Ctrl+X");
        for repeats in [false, true, true] {
            shift_delete(&browser, cx, repeats);
            assert_eq!(field(&browser, cx), ADDRESS, "{platform:?}");
            assert_eq!(visited(&browser), VISITED.len(), "{platform:?}");
            assert_eq!(clipboard(cx).as_deref(), Some("clip"), "{platform:?}");
        }
        cx.simulate_clipboard_refusing_writes(false);
        for _ in 0..3 {
            shift_delete(&browser, cx, true);
            assert_eq!(
                field(&browser, cx),
                "https://alpha.example/",
                "{platform:?}: the same hold cuts once the clipboard takes it"
            );
            assert_eq!(visited(&browser), VISITED.len(), "{platform:?}");
            assert_eq!(clipboard(cx).as_deref(), Some("one"), "{platform:?}");
        }
    }
}

#[gpui::test]
fn a_hold_whose_cut_is_confirmed_late_cuts_once(cx: &mut TestAppContext) {
    const ADDRESS: &str = "https://alpha.example/one";
    let selected = |cx: &mut TestAppContext, platform| {
        let browser = searching(cx, platform);
        browser.keys(cx, "cmd-a");
        browser.typed(cx, ADDRESS);
        browser.keys(cx, "shift-left shift-left shift-left");
        browser
    };
    for platform in [Platform::Linux, Platform::Windows] {
        for confirmed in [true, false] {
            let at = format!("{platform:?}, confirmed {confirmed}");
            let first = selected(cx, platform);
            let answer = cx.defer_next_clipboard_write();
            shift_delete(&first, cx, false);
            assert_eq!(
                field(&first, cx),
                ADDRESS,
                "{at}: not cut before the answer"
            );
            assert_eq!(visited(&first), VISITED.len(), "{at}");
            answer(confirmed);
            cx.run_until_parked();
            let left = if confirmed {
                "https://alpha.example/"
            } else {
                ADDRESS
            };
            assert_eq!(field(&first, cx), left, "{at}");
            let next = selected(cx, platform);
            for _ in 0..3 {
                shift_delete(&next, cx, true);
            }
            let left = if confirmed {
                ADDRESS
            } else {
                "https://alpha.example/"
            };
            assert_eq!(field(&next, cx), left, "{at}: one hold cuts one time");
            assert_eq!(visited(&next), VISITED.len(), "{at}");
        }
    }
}

#[gpui::test]
fn shift_delete_removes_the_row_that_completes_inline(cx: &mut TestAppContext) {
    for platform in [Platform::Linux, Platform::Windows] {
        let browser = searching(cx, platform);
        assert!(
            browser
                .handle
                .read_view(cx, |view, app| view.panel.input.read(app).has_completion()),
            "{platform:?}: the first row completes inline"
        );
        browser.keys(cx, "shift-delete");
        assert_eq!(visited(&browser), VISITED.len() - 1, "{platform:?}");
        assert_eq!(field(&browser, cx), "alpha", "{platform:?}");
        assert_eq!(clipboard(cx).as_deref(), Some("clip"), "{platform:?}");
    }
}
