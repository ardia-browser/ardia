use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::Weak;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSPanel, NSWindow};
use objc2_foundation::MainThreadMarker;

use crate::coordinator::AppCoordinator;
use crate::platform::question_keys_report::{KeyBehindQuestion, Reported};

pub fn install(coordinator: Weak<AppCoordinator>) {
    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    if INSTALLED.replace(true) {
        return;
    }
    let reported = Reported::default();
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        let shown = unsafe { event.as_ref() };
        if let Some(press) = behind_a_question(main_thread, shown, &coordinator) {
            reported.report(press);
        }
        event.as_ptr()
    });
    let mask: u64 = 1 << NSEventType::KeyDown.0;
    let monitor: Option<Retained<AnyObject>> = unsafe {
        msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: mask, handler: &*handler]
    };
    std::mem::forget(monitor);
    std::mem::forget(handler);
}

fn behind_a_question(
    main_thread: MainThreadMarker,
    event: &NSEvent,
    coordinator: &Weak<AppCoordinator>,
) -> Option<KeyBehindQuestion> {
    let app = NSApplication::sharedApplication(main_thread);
    let question = app.modalWindow()?;
    let window = event.window(main_thread)?;
    if part_of(window.clone(), &question) || window.worksWhenModal() {
        return None;
    }
    Some(KeyBehindQuestion {
        question: question.windowNumber(),
        window_kind: window_kind(&window, coordinator),
        key_code: event.keyCode(),
        app_active: app.isActive(),
    })
}

fn part_of(window: Retained<NSWindow>, question: &NSWindow) -> bool {
    std::iter::successors(Some(window), |window| {
        window.sheetParent().or_else(|| window.parentWindow())
    })
    .any(|window| std::ptr::eq(&*window, question))
}

fn window_kind(window: &NSWindow, coordinator: &Weak<AppCoordinator>) -> &'static str {
    if crate::mouse_shortcuts::is_settings_window(window.windowNumber()) {
        return "settings";
    }
    let kind = coordinator.upgrade().and_then(|coordinator| {
        let id = coordinator.window_of_native(std::ptr::from_ref(window) as usize)?;
        let state = coordinator.store().snapshot();
        state.window(id.as_str()).map(|window| window.kind.key())
    });
    kind.unwrap_or_else(|| {
        if window.downcast_ref::<NSPanel>().is_some() {
            "panel"
        } else {
            "other"
        }
    })
}
