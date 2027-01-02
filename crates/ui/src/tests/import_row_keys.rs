use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, WindowHandle};

use super::import_steps::{arc, click, open, two_profiles};
use super::radio_keys::{on_option, tab_to};
use super::support::OpenWindow;
use crate::host_data::ImportBrowser;
use crate::import::{ImportWindowView, Stage};

fn press(v: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key");
    v.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    v.simulate_event(KeyUpEvent { keystroke });
    v.run_until_parked();
}

fn ticked(cx: &mut TestAppContext, handle: WindowHandle<ImportWindowView>, row: &str) -> bool {
    handle.read_view(cx, |view, _| {
        let (kind, id) = row.split_once(':').expect("a row key");
        let picked = match kind {
            "import-space" => &view.spaces,
            _ => &view.source_profiles,
        };
        picked.iter().any(|found| found == id)
    })
}

fn every_row_answers_the_keyboard(
    cx: &mut TestAppContext,
    browser: ImportBrowser,
    rows: [(&str, bool); 2],
) {
    let (_host, handle) = open(cx, browser);
    click(cx, handle, "import-start");
    assert_eq!(
        handle.read_view(cx, |view, _| view.stage().clone()),
        Stage::Profiles
    );
    let mut v = VisualTestContext::from_window(handle.into(), cx);
    let boxed = rows.map(|(row, _)| format!("{row}-box"));
    tab_to(&mut v, "tab", &boxed[0]);
    for (at, (row, on)) in rows.into_iter().enumerate() {
        if at > 0 {
            v.simulate_keystrokes("tab");
        }
        assert!(on_option(&mut v, &boxed[at]), "one Tab reaches {row}");
        for (key, expected) in [("space", !on), ("enter", on)] {
            press(&mut v, key);
            for (other, (name, start)) in rows.into_iter().enumerate() {
                let wanted = if other == at { expected } else { start };
                assert_eq!(
                    ticked(&mut v, handle, name),
                    wanted,
                    "{key} on {row}: {name}"
                );
            }
            assert!(
                on_option(&mut v, &boxed[at]),
                "{key} keeps the ring on {row}"
            );
        }
    }
    v.simulate_keystrokes("tab");
    for row in &boxed {
        assert!(!on_option(&mut v, row), "the last row is one Tab stop");
    }
    v.simulate_keystrokes("shift-tab");
    assert!(
        on_option(&mut v, &boxed[1]),
        "Shift-Tab returns to the last row"
    );
}

#[gpui::test]
fn tab_reaches_each_import_profile_and_space_or_enter_toggles_it(cx: &mut TestAppContext) {
    every_row_answers_the_keyboard(
        cx,
        two_profiles(),
        [
            ("import-profile:Default", true),
            ("import-profile:Profile 1", false),
        ],
    );
}

#[gpui::test]
fn tab_reaches_each_import_space_and_space_or_enter_toggles_it(cx: &mut TestAppContext) {
    every_row_answers_the_keyboard(
        cx,
        arc(),
        [("import-space:home", true), ("import-space:work", true)],
    );
}
