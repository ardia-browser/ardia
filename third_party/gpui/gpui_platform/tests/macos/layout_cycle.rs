use super::*;

thread_local! {
    static ON_LAYOUT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

extern "C" fn layout(this: &AnyObject, _: Sel) {
    let _: () = unsafe { msg_send![super(this, class!(NSView)), layout] };
    if let Some(run) = ON_LAYOUT.take() {
        run();
    }
}

fn layout_probe() -> Retained<AnyObject> {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    let class = CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"GPUILayoutProbe", class!(NSView)).unwrap();
        unsafe { builder.add_method(sel!(layout), layout as extern "C" fn(_, Sel)) };
        builder.register()
    });
    unsafe { msg_send![*class, new] }
}

pub(super) fn run() {
    let platform = MacPlatform::new_attached();
    let mut params = window_params(None);
    params.titlebar = Some(gpui::TitlebarOptions {
        appears_transparent: true,
        traffic_light_position: Some(point(px(22.), px(18.))),
        ..Default::default()
    });
    let window: Rc<dyn PlatformWindow> = platform
        .open_window(
            WindowHandle::<Blank>::new(WindowId::from(98)).into(),
            params,
        )
        .unwrap()
        .into();
    let ns = gpui_ns_window(&*window);
    let view = match window.window_handle().unwrap().as_raw() {
        RawWindowHandle::AppKit(handle) => handle.ns_view.as_ptr().cast::<AnyObject>(),
        _ => unreachable!(),
    };
    let probe = layout_probe();
    unsafe {
        let content: *mut AnyObject = msg_send![ns, contentView];
        let _: () = msg_send![content, addSubview: &*probe];
        let _: () = msg_send![ns, layoutIfNeeded];
    }
    let (frames, mut frame) = counter();
    let (required, mut require) = counter();
    window.on_request_frame(Box::new(move |request| {
        frame();
        if request.require_presentation {
            require();
        }
    }));
    let (inputs, mut input) = counter();
    window.on_input(Box::new(move |event| {
        let pinched = matches!(event, PlatformInput::Pinch(_));
        if pinched || matches!(event, PlatformInput::MouseDown(_)) {
            input();
        }
        DispatchEventResult {
            invalidated: pinched,
            ..Default::default()
        }
    }));
    let (appearances, change) = counter();
    window.on_appearance_changed(change);
    set_window_appearance(ns, c"NSAppearanceNameAqua");
    unsafe {
        let _: () = msg_send![view, viewDidChangeEffectiveAppearance];
    }
    assert!(run_main_queue_until(|| appearances.get() == 1));
    let before = frames.get();
    let start = close_button_frame(unsafe { &*ns });
    let during = Rc::new(Cell::new(None));
    ON_LAYOUT.set(Some(Box::new({
        let window = window.clone();
        let during = during.clone();
        let frames = frames.clone();
        move || unsafe {
            window.set_traffic_light_position(point(px(30.), px(20.)));
            let _: () = msg_send![ns, windowDidResize: ptr::null_mut::<AnyObject>()];
            let button = close_button_frame(&*ns);
            let pinch = magnify_event(&*ns, 300., 300., PHASE_BEGAN);
            let _: () = msg_send![view, magnifyWithEvent: &*pinch];
            let swipe = swipe_back_event(&*ns, 300., 300.);
            let _: () = msg_send![view, swipeWithEvent: &*swipe];
            let pinch_frames = frames.get() - before;
            window.draw_with_next_commit();
            let layer: *mut AnyObject = msg_send![view, layer];
            let _: () = msg_send![view, displayLayer: layer];
            let _: () = msg_send![view, displayLayer: layer];
            during.set(Some((button.x, pinch_frames, frames.get() - before)));
        }
    })));
    unsafe {
        let _: () = msg_send![&*probe, setNeedsLayout: Bool::YES];
        let _: () = msg_send![ns, layoutIfNeeded];
    }
    let (x, pinch, total) = during.get().expect("AppKit ran the probe's layout");
    println!("NSView layout: nested frames={total}, pinch frames={pinch}, button x={x}");
    assert_eq!(inputs.get(), 2);
    set_window_appearance(ns, c"NSAppearanceNameDarkAqua");
    unsafe {
        let _: () = msg_send![view, viewDidChangeEffectiveAppearance];
    }
    assert!(run_main_queue_until(
        || required.get() == 1 && appearances.get() == 2
    ));
    let placed = close_button_frame(unsafe { &*ns });
    assert_eq!((placed.x, placed.y), (30., 20.));
    println!("After layout: required frames=1, Aqua/DarkAqua callbacks=2, button x=30");
    if window.debug_state()["frame_source"]["gesture_present"] == true {
        assert!(run_main_queue_until(|| !in_gesture_mode(&*window)));
        let key = ns_string(c"GPUITransactionProbe");
        let marker: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
        let before = frames.get();
        unsafe {
            let pinch = magnify_event(&*ns, 300., 300., PHASE_BEGAN);
            let _: () = msg_send![class!(CATransaction), setValue: &*marker, forKey: &*key];
            let _: () = msg_send![view, magnifyWithEvent: &*pinch];
            let value: *mut AnyObject = msg_send![class!(CATransaction), valueForKey: &*key];
            assert!(
                ptr::eq(value, &*marker),
                "the gesture flushed the caller's transaction"
            );
        }
        assert_eq!(
            frames.get(),
            before + 1,
            "a normal pinch still draws immediately"
        );
        println!("Ordinary pinch: one synchronous draw, caller's CA transaction intact");
    }
    assert_eq!((x, pinch, total), (start.x, 0, 0));
    drop(window);
}
