use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ardia_app::webkit::WebKitEvent;
use ardia_app::webkit::page::{self, PageSpec};
use ardia_state::TabId;
use objc2::rc::{Retained, Weak, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::WKWebView;

use crate::common::native::pump_until;

const ENTERING: isize = 1;
const IN_FULLSCREEN: isize = 2;
const LEAVING: isize = 3;
const PAGE: &str = "<!doctype html><title>Full</title><canvas></canvas><script>document.querySelector('canvas').getContext('2d').fillRect(0, 0, 9, 9)</script>";
const ENTER: &str = "document.documentElement.requestFullscreen(); 1";

pub(super) const NEVER_REACHED: i32 = 60;
pub(super) const CONTROLLER_LEAKED: i32 = 61;
pub(super) const WEB_VIEW_LEAKED: i32 = 62;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Moment {
    Asking,
    Entering,
    FailedEntering,
    Showing,
    Leaving,
    Crashed,
}

pub(super) fn opens_windows_here() -> bool {
    std::env::var_os("CI").is_some() || std::env::var_os("ARDIA_TEST_DESKTOP").is_some()
}

fn state(web: &WKWebView) -> isize {
    unsafe { msg_send![web, fullscreenState] }
}

fn run(web: &WKWebView, script: &str) {
    unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str(script), None) };
}

fn turn_once() {
    autoreleasepool(|_| unsafe {
        let run_loop: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
        let until: Retained<AnyObject> =
            msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.002f64];
        let mode = NSString::from_str("kCFRunLoopDefaultMode");
        let _: bool = msg_send![&*run_loop, runMode: &*mode, beforeDate: &*until];
    });
}

fn turn_until(seconds: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs(seconds);
    while std::time::Instant::now() < end {
        if autoreleasepool(|_| done()) {
            return true;
        }
        turn_once();
    }
    false
}

fn fullscreen_window() -> Option<Retained<AnyObject>> {
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let windows: Retained<NSArray<AnyObject>> = msg_send![&*app, windows];
        windows.iter().find(|window| {
            window
                .class()
                .name()
                .to_string_lossy()
                .contains("FullScreenWindow")
        })
    }
}

fn on_screen(window: &AnyObject) -> bool {
    unsafe { msg_send![window, isVisible] }
}

fn controller() -> Option<Retained<AnyObject>> {
    fullscreen_window().and_then(|window| unsafe { msg_send![&*window, windowController] })
}

fn host_window(web: &WKWebView) -> Retained<AnyObject> {
    let frame = NSRect::new(NSPoint::new(40.0, 40.0), NSSize::new(800.0, 600.0));
    unsafe {
        let window: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        let window: Retained<AnyObject> = msg_send![
            window,
            initWithContentRect: frame,
            styleMask: 1usize | 2 | 8,
            backing: 2usize,
            defer: false
        ];
        let _: () = msg_send![&*window, setReleasedWhenClosed: false];
        let content: Retained<AnyObject> = msg_send![&*window, contentView];
        let _: () = msg_send![&*content, addSubview: web];
        let _: () = msg_send![&*window, orderFrontRegardless];
        window
    }
}

fn reach(moment: Moment, tab: &TabId, web: &WKWebView) -> bool {
    let asked = std::cell::Cell::new(std::time::Instant::now() - Duration::from_secs(9));
    let ask = || {
        if asked.get().elapsed() > Duration::from_secs(1) {
            asked.set(std::time::Instant::now());
            run(web, ENTER);
        }
    };
    if moment == Moment::Asking {
        return turn_until(30, || {
            ask();
            fullscreen_window().is_some()
        });
    }
    let entering = turn_until(30, || {
        if state(web) == 0 {
            ask();
        }
        state(web) != 0 && fullscreen_window().is_some_and(|window| on_screen(&window))
    });
    let (Some(window), Some(controller)) = (fullscreen_window(), controller()) else {
        return false;
    };
    if !entering {
        return false;
    }
    if moment == Moment::Entering {
        return state(web) == ENTERING;
    }
    if moment == Moment::Crashed {
        unsafe {
            let _: () = msg_send![web, _killWebContentProcess];
        }
        return turn_until(20, || !on_screen(&window));
    }
    if moment == Moment::FailedEntering {
        unsafe {
            let _: () = msg_send![&*controller, windowDidFailToEnterFullScreen: &*window];
        }
        return turn_until(20, || state(web) == 0);
    }
    let shown = turn_until(20, || state(web) == IN_FULLSCREEN);
    if !shown || moment == Moment::Showing {
        return shown;
    }
    page::exit_fullscreen(tab);
    turn_until(20, || state(web) != IN_FULLSCREEN) && state(web) == LEAVING
}

pub(super) fn close_during(moment: Moment, scratch: &Path) -> i32 {
    let file = scratch.join("page.html");
    if std::fs::write(&file, PAGE).is_err() {
        return NEVER_REACHED;
    }
    let tab = TabId::new("fullscreen-close");
    let spec = PageSpec {
        tab: tab.clone(),
        profile: "fullscreen-close".into(),
        private: true,
        url: format!("file://{}", file.display()),
        zoom: 1.0,
        muted: true,
        inspectable: false,
        hidden_until_painted: false,
        backdrop: None,
        generation: page::next_generation(),
        history: page::OpeningHistory::Saved,
        sink: Arc::new(|_: TabId, _: WebKitEvent| {}),
    };
    let held = autoreleasepool(|_| {
        let web = page::open(spec)
            .and_then(|handle| unsafe { Retained::retain(handle.0.cast::<WKWebView>()) })?;
        unsafe {
            let preferences = web.configuration().preferences();
            let _: () = msg_send![&*preferences, setElementFullscreenEnabled: true];
        }
        let window = host_window(&web);
        let loaded = pump_until(20, || unsafe {
            web.title().is_some_and(|title| title.to_string() == "Full") && !web.isLoading()
        });
        let reached = loaded && reach(moment, &tab, &web);
        let controller = controller().map(|controller| Weak::from_retained(&controller));
        reached
            .then_some(controller)
            .flatten()
            .map(|controller| (window, Weak::from_retained(&web), controller))
    });
    let Some((window, web, controller)) = held else {
        return NEVER_REACHED;
    };
    autoreleasepool(|_| page::close(&tab));
    let controller_gone = turn_until(20, || controller.load().is_none());
    let web_gone = turn_until(20, || web.load().is_none());
    autoreleasepool(|_| unsafe {
        let _: () = msg_send![&*window, close];
    });
    if !controller_gone {
        CONTROLLER_LEAKED
    } else if !web_gone {
        WEB_VIEW_LEAKED
    } else {
        0
    }
}
