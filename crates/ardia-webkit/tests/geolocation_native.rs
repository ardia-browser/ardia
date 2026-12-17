#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use ardia_webkit::geolocation::{self, Position};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSSize, NSString, NSURL};
    use objc2_web_kit::{
        WKNavigation, WKNavigationDelegate, WKScriptMessage, WKScriptMessageHandler, WKUIDelegate,
        WKUserContentController, WKWebView, WKWebViewConfiguration,
    };

    struct Ivars {
        result: Rc<RefCell<Option<String>>>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Ivars]
        struct GeoTestDelegate;

        unsafe impl NSObjectProtocol for GeoTestDelegate {}

        unsafe impl WKScriptMessageHandler for GeoTestDelegate {
            #[unsafe(method(userContentController:didReceiveScriptMessage:))]
            fn did_receive(
                &self,
                _controller: &WKUserContentController,
                message: &WKScriptMessage,
            ) {
                let body = unsafe { message.body() };
                if let Some(text) = body.downcast_ref::<NSString>() {
                    *self.ivars().result.borrow_mut() = Some(text.to_string());
                }
            }
        }

        unsafe impl WKUIDelegate for GeoTestDelegate {}

        impl GeoTestDelegate {
            #[unsafe(method(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
            fn request_location(
                &self,
                _web: &WKWebView,
                _origin: &AnyObject,
                _frame: &AnyObject,
                handler: &block2::DynBlock<dyn Fn(isize)>,
            ) {
                handler.call((1,));
            }

            #[unsafe(method(webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
            fn request_location_public(
                &self,
                _web: &WKWebView,
                _origin: &AnyObject,
                _frame: &AnyObject,
                handler: &block2::DynBlock<dyn Fn(isize)>,
            ) {
                handler.call((1,));
            }
        }

        unsafe impl WKNavigationDelegate for GeoTestDelegate {
            #[unsafe(method(webView:didFinishNavigation:))]
            fn did_finish(&self, web: &WKWebView, _nav: Option<&WKNavigation>) {
                let js = NSString::from_str(
                    "navigator.geolocation.getCurrentPosition(\
                     p => window.webkit.messageHandlers.geo.postMessage('ok:' + p.coords.latitude + ',' + p.coords.longitude + ',' + p.coords.accuracy + ',' + p.coords.altitude),\
                     e => window.webkit.messageHandlers.geo.postMessage('err:' + e.code + ':' + e.message),\
                     { timeout: 500, enableHighAccuracy: true }\
                    );",
                );
                unsafe {
                    web.evaluateJavaScript_completionHandler(&js, None);
                }
            }
        }
    );

    fn run_case(
        mtm: MainThreadMarker,
        attach_provider: bool,
        source: Option<geolocation::TestSource>,
    ) -> String {
        geolocation::set_test_source(source);
        let result = Rc::new(RefCell::new(None::<String>));
        let delegate: Retained<GeoTestDelegate> = {
            let this = GeoTestDelegate::alloc(mtm).set_ivars(Ivars {
                result: Rc::clone(&result),
            });
            unsafe { msg_send![super(this), init] }
        };
        let config = unsafe { WKWebViewConfiguration::new(mtm) };
        if attach_provider {
            geolocation::attach(&config);
        }
        let controller = unsafe { config.userContentController() };
        unsafe {
            controller.addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*delegate),
                &NSString::from_str("geo"),
            );
        }
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 240.0));
        let window: Retained<AnyObject> = unsafe {
            let alloc: *mut AnyObject = msg_send![class!(NSWindow), alloc];
            let raw: *mut AnyObject = msg_send![
                alloc,
                initWithContentRect: frame,
                styleMask: 1usize,
                backing: 2usize,
                defer: Bool::NO
            ];
            Retained::from_raw(raw).unwrap()
        };
        let web = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config)
        };
        unsafe {
            let _: () = msg_send![&*web, _setWindowOcclusionDetectionEnabled: Bool::NO];
            web.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            let _: () = msg_send![&*window, setContentView: &*web];
            let _: () = msg_send![&*window, orderBack: std::ptr::null::<AnyObject>()];
            let base = NSURL::URLWithString(&NSString::from_str("https://example.com/"));
            let _ = web.loadHTMLString_baseURL(
                &NSString::from_str("<html><body>geo</body></html>"),
                base.as_deref(),
            );
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let app: Retained<AnyObject> =
            unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let mode = NSString::from_str("kCFRunLoopDefaultMode");
        while result.borrow().is_none() && Instant::now() < deadline {
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            unsafe {
                let event: Option<Retained<AnyObject>> = msg_send![
                    &*app,
                    nextEventMatchingMask: usize::MAX,
                    untilDate: &*until,
                    inMode: &*mode,
                    dequeue: Bool::YES
                ];
                if let Some(event) = event {
                    let _: () = msg_send![&*app, sendEvent: &*event];
                }
            }
        }
        unsafe {
            controller.removeScriptMessageHandlerForName(&NSString::from_str("geo"));
            web.setUIDelegate(None);
            web.setNavigationDelegate(None);
            let _: () = msg_send![&*window, close];
        }
        geolocation::set_test_source(None);
        result.borrow().clone().unwrap_or_else(|| "timeout".into())
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("geolocation_native must run on the main thread");
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let _: Bool = msg_send![&*app, setActivationPolicy: 1isize];
            let _: () = msg_send![&*app, finishLaunching];
        }

        let without_provider = run_case(mtm, false, None);
        assert_eq!(
            without_provider, "err:3:Timeout expired",
            "expected timeout when no geolocation provider is attached"
        );

        let got_position = run_case(
            mtm,
            true,
            Some(Box::new(|high_accuracy| {
                assert!(high_accuracy);
                Ok(Position {
                    timestamp: 1_700_000_000.0,
                    latitude: 37.7749,
                    longitude: -122.4194,
                    accuracy: 12.5,
                    altitude: Some(42.0),
                    altitude_accuracy: Some(3.0),
                    heading: Some(90.0),
                    speed: Some(1.5),
                })
            })),
        );
        assert_eq!(got_position, "ok:37.7749,-122.4194,12.5,42");

        let got_error = run_case(
            mtm,
            true,
            Some(Box::new(|_| Err("Location access is denied.".into()))),
        );
        assert_eq!(got_error, "err:2:Location access is denied.");
    }
}
