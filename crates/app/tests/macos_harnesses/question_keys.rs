pub(crate) fn run() {
    macos::run();
}

mod macos {
    use std::sync::Weak;
    use std::time::Duration;

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventMask,
        NSEventModifierFlags, NSEventType, NSModalSession, NSPanel, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
    use serde_json::{Value, json};

    const ESCAPE: u16 = 53;
    const RETURN: u16 = 36;

    fn frame() -> NSRect {
        NSRect::new(NSPoint::new(80., 80.), NSSize::new(320., 240.))
    }

    fn window(main_thread: MainThreadMarker) -> Retained<NSWindow> {
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main_thread),
                frame(),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window
    }

    fn pump(app: &NSApplication) {
        let end = NSDate::dateWithTimeIntervalSinceNow(0.3);
        while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&end),
            unsafe { NSDefaultRunLoopMode },
            true,
        ) {
            app.sendEvent(&event);
        }
    }

    fn post(app: &NSApplication, window: &NSWindow, key_code: u16) {
        let characters = NSString::from_str(if key_code == ESCAPE { "\u{1b}" } else { "\r" });
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::new(0., 0.),
            NSEventModifierFlags::empty(),
            0.,
            window.windowNumber(),
            None,
            &characters,
            &characters,
            false,
            key_code,
        )
        .expect("a key event");
        app.postEvent_atStart(&event, false);
    }

    fn run_the_question(app: &NSApplication, session: NSModalSession) {
        for _ in 0..30 {
            unsafe { app.runModalSession(session) };
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(super) fn run() {
        if std::env::var_os("CI").is_none() && std::env::var_os("ARDIA_TEST_DESKTOP").is_none() {
            println!(
                "skipped: opens a question; set ARDIA_TEST_DESKTOP=1 on a Mac nobody is using"
            );
            return;
        }
        let main_thread = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(main_thread);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let started = telemetry::test_client::start_isolated(true);
        app::question_keys::install(Weak::new());
        let behind = window(main_thread);
        let question = window(main_thread);
        let allowed = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(main_thread),
            frame(),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { allowed.setReleasedWhenClosed(false) };
        allowed.setWorksWhenModal(true);
        behind.orderFront(None);
        allowed.orderFront(None);
        post(&app, &behind, ESCAPE);
        pump(&app);

        let session = app.beginModalSessionForWindow(&question);
        assert!(app.modalWindow().is_some(), "the question blocks the app");
        for (window, key_code) in [
            (&*question, ESCAPE),
            (&**allowed, ESCAPE),
            (&*behind, RETURN),
            (&*behind, ESCAPE),
        ] {
            post(&app, window, key_code);
            run_the_question(&app, session);
        }
        unsafe { app.endModalSession(session) };
        for window in [&*question, &**allowed, &*behind] {
            window.orderOut(None);
        }

        assert!(started.client.persist_now(Duration::from_secs(60)));
        let local = started.folder().join("Telemetry").join("local");
        let warnings: Vec<Value> = std::fs::read_dir(local)
            .expect("the local record")
            .flatten()
            .filter_map(|day| std::fs::read_to_string(day.path()).ok())
            .flat_map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .collect::<Vec<_>>()
            })
            .filter(|line| line["kind"] == "log")
            .collect();

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let attributes = &warnings[0]["attributes"];
        assert_eq!(
            (&attributes["window_kind"], &attributes["key"]),
            (&json!("other"), &json!("return"))
        );
        println!("a key press behind a question is warned about");
    }
}
