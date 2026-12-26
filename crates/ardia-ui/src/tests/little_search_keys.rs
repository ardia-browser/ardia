use ardia_state::platform::Platform;
use gpui::{
    AnyWindowHandle, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent, PlatformInput,
    TestAppContext,
};

use super::support::Browser;

fn send(bar: AnyWindowHandle, cx: &mut TestAppContext, event: PlatformInput) -> bool {
    let left = bar.update(cx, |_, window, cx| {
        window.dispatch_event(event, cx).propagate
    });
    cx.run_until_parked();
    left.expect("the bar is open")
}

fn types(bar: AnyWindowHandle, cx: &mut TestAppContext, keys: &'static str, is_held: bool) -> bool {
    let event = KeyDownEvent {
        keystroke: Keystroke::parse(keys).expect("keys"),
        is_held,
        prefer_character_input: false,
    };
    send(bar, cx, PlatformInput::KeyDown(event))
}

#[gpui::test]
fn the_search_bar_ignores_a_key_held_since_before_it_opened(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Linux);
    let bar = cx
        .update(|cx| crate::little_search::open(browser.host.clone(), true, cx))
        .expect("the search bar opens");
    cx.run_until_parked();
    gpui::note_key_repeats(false);
    for modifiers in [Modifiers::control(), Modifiers::none()] {
        let let_go = ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        };
        send(bar, cx, PlatformInput::ModifiersChanged(let_go));
    }
    for keys in ["k", "ctrl-alt-k", "k"] {
        assert!(!types(bar, cx, keys, true), "{keys}");
    }
    assert!(types(bar, cx, "k", false), "a new press types");
    assert!(types(bar, cx, "k", true), "and so do its repeats");
}
