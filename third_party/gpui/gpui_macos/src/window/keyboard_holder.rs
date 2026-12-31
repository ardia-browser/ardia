use std::cell::Cell;

use objc2::{MainThreadOnly as _, rc::Retained};
use objc2_app_kit::{NSApplication, NSWindow};

thread_local! {
    static RAISING: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(crate) fn a_question_blocks_the_app(window: &NSWindow) -> bool {
    question_over(window).is_some()
}

pub(crate) fn show_in_front_with_keyboard(window: &NSWindow) {
    let question = question_over(window);
    window.makeKeyAndOrderFront(None);
    if let Some(question) = question {
        question.makeKeyAndOrderFront(None);
    }
}

pub(crate) fn raise_from_another_space(window: &NSWindow) {
    RAISING.set(Some(std::ptr::from_ref(window).addr()));
    window.orderOut(None);
    show_in_front_with_keyboard(window);
    RAISING.set(None);
}

pub(crate) fn only_holds_the_keyboard_in_passing(window: &NSWindow) -> bool {
    passes_by(RAISING.get(), std::ptr::from_ref(window).addr())
}

pub(super) fn passes_by(raising: Option<usize>, window: usize) -> bool {
    raising.is_some_and(|raised| raised != window)
}

pub(crate) fn give_keyboard(window: &NSWindow) {
    match question_over(window) {
        Some(question) => question.makeKeyWindow(),
        None => window.makeKeyWindow(),
    }
}

fn question_over(window: &NSWindow) -> Option<Retained<NSWindow>> {
    NSApplication::sharedApplication(window.mtm())
        .modalWindow()
        .filter(|question| !std::ptr::eq(&**question, window))
}
