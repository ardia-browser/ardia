use std::sync::Arc;

use objc2::runtime::NSObject;
use objc2::{AnyThread, DefinedClass, define_class};
use objc2_foundation::{NSSize, NSString};
use parking_lot::Mutex;

use super::*;

struct Stage {
    frame: NSRect,
    screen: Option<Retained<StageWindow>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = Stage]
    struct StageWindow;

    impl StageWindow {
        #[unsafe(method(windowNumber))]
        fn number(&self) -> isize {
            42
        }

        #[unsafe(method(isVisible))]
        fn visible(&self) -> bool {
            true
        }

        #[unsafe(method(isMiniaturized))]
        fn miniaturized(&self) -> bool {
            false
        }

        #[unsafe(method(styleMask))]
        fn style(&self) -> u64 {
            0
        }

        #[unsafe(method(screen))]
        fn screen(&self) -> *const Self {
            self.ivars()
                .screen
                .as_deref()
                .map_or(std::ptr::null(), |screen| screen as *const Self)
        }

        #[unsafe(method(frame))]
        fn frame(&self) -> NSRect {
            self.ivars().frame
        }
    }
);

fn placed(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    screen: Option<Retained<StageWindow>>,
) -> Retained<StageWindow> {
    let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
    let alloc = StageWindow::alloc().set_ivars(Stage { frame, screen });
    unsafe { msg_send![super(alloc), init] }
}

const ON_SIDEBAR: f64 = 500.0;
const FAR_OUTSIDE: f64 = 100.0;
const OVER_PAGE: f64 = 900.0;

const LEFT_DOWN: usize = 1;
const LEFT_UP: usize = 2;
const LEFT_DRAGGED: usize = 6;

struct Peek {
    _window: Retained<StageWindow>,
    reports: Arc<Mutex<Vec<bool>>>,
}

impl Peek {
    fn out() -> Self {
        let screen = placed(0.0, 0.0, 1800.0, 1000.0, None);
        let window = placed(400.0, 100.0, 1000.0, 700.0, Some(screen));
        let reports = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::clone(&reports);
        let watch = SidebarEdgeWatch {
            hold: 239.0,
            trailing: false,
            while_pressed: true,
            out: true,
        };
        let entry = Watched::new(
            &window,
            watch,
            Arc::new(move |event| sent.lock().push(event.over)),
        );
        WATCHER.with(|cell| {
            let mut watcher = cell.borrow_mut();
            watcher.background = true;
            watcher.watched.insert(WindowId::new("peek"), entry);
        });
        Self {
            _window: window,
            reports,
        }
    }

    fn moved_unseen(&self, x: f64) {
        WATCHER.with(|cell| cell.borrow_mut().background_point = Some((x, 400.0)));
    }

    fn point(&self, x: f64) {
        self.moved_unseen(x);
        check_pointer();
    }

    fn button(&self, kind: usize, x: f64) {
        let event: Retained<AnyObject> = unsafe {
            msg_send![
                class!(NSEvent),
                mouseEventWithType: kind,
                location: NSPoint::new(x, 400.0),
                modifierFlags: 0usize,
                timestamp: 0.0f64,
                windowNumber: 0isize,
                context: std::ptr::null::<AnyObject>(),
                eventNumber: 0isize,
                clickCount: 1isize,
                pressure: 1.0f32
            ]
        };
        note_buttons(&event);
        self.point(x);
    }

    fn reports(&self) -> Vec<bool> {
        self.reports.lock().clone()
    }
}

fn resign() {
    let center: Retained<AnyObject> = unsafe { msg_send![class!(NSNotificationCenter), new] };
    resigned::observe(&center);
    let name = NSString::from_str("NSApplicationDidResignActiveNotification");
    let _: () = unsafe {
        msg_send![&*center, postNotificationName: &*name, object: std::ptr::null::<AnyObject>()]
    };
}

#[test]
fn a_press_in_another_app_far_outside_does_not_pin_the_sidebar() {
    let peek = Peek::out();
    peek.point(ON_SIDEBAR);
    peek.point(FAR_OUTSIDE);
    assert_eq!(peek.reports(), [true]);
    peek.button(LEFT_DRAGGED, FAR_OUTSIDE);
    peek.button(LEFT_DRAGGED, OVER_PAGE);
    assert_eq!(peek.reports(), [true, false]);
}

#[test]
fn a_drag_that_starts_on_the_sidebar_keeps_it_out_until_the_release() {
    let peek = Peek::out();
    peek.point(ON_SIDEBAR);
    peek.button(LEFT_DOWN, ON_SIDEBAR);
    peek.button(LEFT_DRAGGED, FAR_OUTSIDE);
    peek.button(LEFT_DRAGGED, OVER_PAGE);
    assert_eq!(peek.reports(), [true]);
    peek.button(LEFT_UP, OVER_PAGE);
    assert_eq!(peek.reports(), [true, false]);
}

#[test]
fn another_app_becoming_active_checks_the_pointer_again_without_a_mouse_event() {
    let peek = Peek::out();
    peek.point(ON_SIDEBAR);
    peek.moved_unseen(OVER_PAGE);
    assert_eq!(peek.reports(), [true]);
    resign();
    assert_eq!(peek.reports(), [true, false]);
}

#[test]
fn a_pointer_on_the_sidebar_or_a_drag_from_it_outlasts_the_switch_to_another_app() {
    let peek = Peek::out();
    peek.point(ON_SIDEBAR);
    resign();
    assert_eq!(peek.reports(), [true]);
    peek.button(LEFT_DOWN, ON_SIDEBAR);
    peek.button(LEFT_DRAGGED, FAR_OUTSIDE);
    peek.moved_unseen(OVER_PAGE);
    resign();
    assert_eq!(peek.reports(), [true]);
}
