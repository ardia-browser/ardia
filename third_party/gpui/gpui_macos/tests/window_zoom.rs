#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use gpui::{
        Bounds, EmptyView, Platform, TitlebarOptions, WindowHandle, WindowId, WindowKind,
        WindowParams, point, px, size,
    };
    use gpui_macos::MacPlatform;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSView, NSWindowStyleMask};
    use raw_window_handle::RawWindowHandle;

    let _app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    let platform = MacPlatform::new(false);
    let window = platform
        .open_window(
            WindowHandle::<EmptyView>::new(WindowId::from(1u64)).into(),
            WindowParams {
                bounds: Bounds::new(point(px(80.), px(80.)), size(px(640.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    appears_transparent: true,
                    ..Default::default()
                }),
                kind: WindowKind::Normal,
                is_movable: true,
                app_owns_titlebar_drag: false,
                restore_position: false,
                is_resizable: true,
                is_minimizable: true,
                focus: false,
                show: false,
                icon: None,
                display_id: None,
                app_id: None,
                window_min_size: None,
                tabbing_identifier: None,
                use_display_p3: false,
                deep_color: false,
                host_window: None,
            },
        )
        .unwrap();
    let RawWindowHandle::AppKit(handle) = window.window_handle().unwrap().as_raw() else {
        panic!("expected an AppKit window");
    };
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let native = view.window().unwrap();
    assert!(
        native
            .styleMask()
            .contains(NSWindowStyleMask::FullSizeContentView)
    );
    let work_area = native.screen().unwrap().visibleFrame();
    let mut shorter = work_area;
    shorter.origin.y += 2.;
    shorter.size.height -= 2.;
    let mut offset = work_area;
    offset.origin.x += 20.;
    let mut mismatches = Vec::new();
    for style in [native.styleMask(), NSWindowStyleMask::Borderless] {
        native.setStyleMask(style);
        for frame in [shorter, offset] {
            native.setFrame_display(frame, false);
            let maximized = window.is_maximized();
            let zoomed = native.isZoomed();
            println!(
                "{style:?} {:?} GPUI={maximized} AppKit={zoomed}",
                native.frame()
            );
            if maximized != zoomed {
                mismatches.push((style, native.frame(), maximized, zoomed));
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");

    verify_titlebar_double_click(&platform, &window, &native);
}

#[cfg(target_os = "macos")]
fn verify_titlebar_double_click(
    platform: &gpui_macos::MacPlatform,
    window: &Box<dyn gpui::PlatformWindow>,
    native: &objc2_app_kit::NSWindow,
) {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, sel};
    use objc2_app_kit::{NSApplicationActivationPolicy, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSDictionary, NSPoint, NSRect, NSRunLoop, NSSize, NSString};

    let _ = platform;
    let app =
        objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);

    let titled_style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    native.setStyleMask(titled_style);
    native.setAlphaValue(0.0);
    let initial = NSRect::new(NSPoint::new(200.0, 200.0), NSSize::new(640.0, 480.0));
    native.setFrame_display(initial, false);
    native.orderBack(None);

    let spin = |seconds: f64| {
        let until = NSDate::dateWithTimeIntervalSinceNow(seconds);
        NSRunLoop::mainRunLoop().runUntilDate(&until);
    };
    let set_double_click_action = |value: &str| unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let domain = NSString::from_str("NSArgumentDomain");
        let key = NSString::from_str("AppleActionOnDoubleClick");
        let val = NSString::from_str(value);
        let dict = NSDictionary::from_slices(&[&*key], &[&*val]);
        let _: () = msg_send![defaults, setVolatileDomain: &*dict, forName: &*domain];
    };
    let approx = |a: NSRect, b: NSRect| {
        (a.origin.x - b.origin.x).abs() <= 4.0
            && (a.origin.y - b.origin.y).abs() <= 4.0
            && (a.size.width - b.size.width).abs() <= 4.0
            && (a.size.height - b.size.height).abs() <= 4.0
    };

    spin(0.15);
    let rested = native.frame();

    set_double_click_action("None");
    window.titlebar_double_click(true, true);
    spin(0.3);
    assert!(
        approx(native.frame(), rested),
        "None must leave frame untouched: {:?}",
        native.frame()
    );

    set_double_click_action("Fill");
    window.titlebar_double_click(false, true);
    spin(0.3);
    assert!(
        approx(native.frame(), rested),
        "non-resizable window must not fill: {:?}",
        native.frame()
    );

    let supports_fill: Bool = unsafe { msg_send![native, respondsToSelector: sel!(_zoomFill:)] };
    if supports_fill.as_bool() {
        window.titlebar_double_click(true, true);
        spin(0.8);
        let filled = native.frame();
        assert!(
            filled.size.width > rested.size.width + 50.0
                || filled.size.height > rested.size.height + 50.0,
            "first Fill double-click must expand window from {rested:?}, got {filled:?}"
        );

        window.titlebar_double_click(true, true);
        spin(0.8);
        let restored = native.frame();
        assert!(
            approx(restored, rested),
            "second Fill double-click must restore window to {rested:?}, got {restored:?}"
        );
    }

    set_double_click_action("Maximize");
    window.titlebar_double_click(true, true);
    spin(0.8);
    let zoomed = native.frame();
    assert!(
        zoomed.size.width > rested.size.width + 50.0
            || zoomed.size.height > rested.size.height + 50.0,
        "Maximize double-click must zoom window from {rested:?}, got {zoomed:?}"
    );
    window.titlebar_double_click(true, true);
    spin(0.8);
    let unzoomed = native.frame();
    assert!(
        approx(unzoomed, rested),
        "second Maximize double-click must restore window to {rested:?}, got {unzoomed:?}"
    );

    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let domain = NSString::from_str("NSArgumentDomain");
        let _: () = msg_send![defaults, removeVolatileDomainForName: &*domain];
    }
    native.close();
}
