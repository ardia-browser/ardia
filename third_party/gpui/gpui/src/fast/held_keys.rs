use std::cell::RefCell;

use crate::{App, DispatchEventResult, PlatformInput, Window, WindowId};

#[derive(Default)]
struct NativePress {
    is_a_repeat: bool,
    any_shift_names: Vec<String>,
}

thread_local! {
    static NATIVE_PRESS: RefCell<Option<NativePress>> = const { RefCell::new(None) };
    static HELD_SINCE_A_WINDOW_CLOSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[doc(hidden)]
pub fn dispatch_native_key<R>(
    is_a_repeat: bool,
    any_shift_names: Vec<String>,
    dispatch: impl FnOnce() -> R,
) -> R {
    struct Ended;
    impl Drop for Ended {
        fn drop(&mut self) {
            NATIVE_PRESS.take();
        }
    }
    let _ended = Ended;
    NATIVE_PRESS.set(Some(NativePress {
        is_a_repeat,
        any_shift_names,
    }));
    dispatch()
}

#[doc(hidden)]
pub fn note_keys_held_since_a_window_closed(names: Vec<String>) {
    HELD_SINCE_A_WINDOW_CLOSED.set(names);
}

#[doc(hidden)]
pub fn key_held_since_a_window_closed(names: &[String]) -> bool {
    HELD_SINCE_A_WINDOW_CLOSED.with_borrow(|held| names.iter().any(|name| held.contains(name)))
}

#[derive(Clone, Copy)]
enum Press {
    New,
    Repeat,
    InPage {
        marked_repeat: bool,
        held_since_a_window_closed: bool,
    },
}

#[derive(Default)]
pub(crate) struct HeldKey {
    names: Vec<String>,
    pressed_in: Option<WindowId>,
}

impl HeldKey {
    fn outlived_its_window(
        &mut self,
        window: WindowId,
        names: &[String],
        press: Press,
        is_open: impl Fn(WindowId) -> bool,
    ) -> bool {
        let same_key = names.iter().any(|name| self.names.contains(name));
        let closed = self.pressed_in.is_some_and(|origin| !is_open(origin));
        let held = match press {
            Press::New => false,
            Press::Repeat => true,
            Press::InPage {
                held_since_a_window_closed,
                ..
            } if closed => same_key && held_since_a_window_closed,
            Press::InPage { marked_repeat, .. } => same_key && marked_repeat,
        };
        if !held {
            *self = HeldKey {
                names: names.to_vec(),
                pressed_in: Some(window),
            };
            return false;
        }
        same_key && closed
    }
}

pub(crate) fn drop_outlived(
    window: &Window,
    event: &PlatformInput,
    cx: &mut App,
) -> Option<DispatchEventResult> {
    let PlatformInput::KeyDown(press) = event else {
        return None;
    };
    let native = NATIVE_PRESS.take().unwrap_or_default();
    let mut names = native.any_shift_names;
    names.push(press.keystroke.key.clone());
    let kind = if press.is_held || native.is_a_repeat {
        Press::Repeat
    } else {
        Press::New
    };
    let windows = &cx.windows;
    cx.held_key
        .outlived_its_window(window.window_handle().window_id(), &names, kind, |origin| {
            windows.contains_key(origin)
        })
        .then_some(DispatchEventResult {
            propagate: false,
            default_prevented: true,
            invalidated: false,
        })
}

impl App {
    #[doc(hidden)]
    pub fn page_key_outlived_its_window(
        &mut self,
        window: WindowId,
        names: &[String],
        marked_repeat: bool,
        held_since_a_window_closed: bool,
    ) -> bool {
        let windows = &self.windows;
        self.held_key.outlived_its_window(
            window,
            names,
            Press::InPage {
                marked_repeat,
                held_since_a_window_closed,
            },
            |origin| windows.contains_key(origin),
        )
    }
}
