use std::cell::RefCell;

use ardia_engine::NativeViewHandle;

#[cfg(all(target_os = "macos", not(test)))]
use objc2::rc::{Retained, Weak};
#[cfg(all(target_os = "macos", not(test)))]
use objc2::runtime::AnyObject;

#[derive(Default)]
struct Confirmation {
    generation: u64,
    active: Option<u64>,
    input: bool,
    #[cfg(all(target_os = "macos", not(test)))]
    page: Option<Weak<AnyObject>>,
}

impl Confirmation {
    fn arm(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.active = Some(self.generation);
        self.input = false;
        self.generation
    }

    fn take(&mut self, generation: u64) -> Option<bool> {
        if self.active != Some(generation) {
            return None;
        }
        self.active = None;
        #[cfg(all(target_os = "macos", not(test)))]
        {
            self.page = None;
        }
        Some(std::mem::take(&mut self.input))
    }
}

thread_local! {
    static CONFIRMATION: RefCell<Confirmation> = RefCell::new(Confirmation::default());
}

pub fn arm(page: Option<NativeViewHandle>) -> u64 {
    install_monitor();
    CONFIRMATION.with(|current| {
        let mut current = current.borrow_mut();
        #[cfg(all(target_os = "macos", not(test)))]
        {
            current.page = page.and_then(|page| {
                objc2::MainThreadMarker::new()?;
                let view = unsafe { Retained::retain(page.0.cast::<AnyObject>()) }?;
                Some(Weak::from_retained(&view))
            });
        }
        #[cfg(any(not(target_os = "macos"), test))]
        let _ = page;
        current.arm()
    })
}

pub fn take(generation: u64) -> bool {
    CONFIRMATION
        .with(|current| current.borrow_mut().take(generation))
        .is_some_and(|input| input || !monitors_input())
}

#[cfg(all(target_os = "macos", not(test)))]
fn monitors_input() -> bool {
    true
}

#[cfg(any(not(target_os = "macos"), test))]
fn monitors_input() -> bool {
    false
}

#[cfg(all(target_os = "macos", not(test)))]
fn note_native_input(event: &AnyObject, mouse: bool) {
    use objc2::{class, msg_send};
    use objc2_foundation::NSPoint;

    let armed = CONFIRMATION.with(|current| {
        let current = current.borrow();
        Some((current.active?, current.page.as_ref()?.load()?))
    });
    let Some((generation, view)) = armed else {
        return;
    };
    let matches = unsafe {
        let window: *mut AnyObject = msg_send![event, window];
        let owner: *mut AnyObject = msg_send![&*view, window];
        let hidden: bool = msg_send![&*view, isHiddenOrHasHiddenAncestor];
        if window.is_null() || window != owner || hidden {
            return;
        }
        let target: *mut AnyObject = if mouse {
            let content: *mut AnyObject = msg_send![window, contentView];
            if content.is_null() {
                return;
            }
            let frame: *mut AnyObject = msg_send![content, superview];
            let frame = if frame.is_null() { content } else { frame };
            let point: NSPoint = msg_send![event, locationInWindow];
            msg_send![frame, hitTest: point]
        } else {
            msg_send![window, firstResponder]
        };
        let is_view: bool = !target.is_null() && msg_send![target, isKindOfClass: class!(NSView)];
        is_view && (std::ptr::eq(target, &*view) || msg_send![target, isDescendantOf: &*view])
    };
    if matches {
        CONFIRMATION.with(|current| {
            let mut current = current.borrow_mut();
            if current.active == Some(generation) {
                current.input = true;
            }
        });
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn install_monitor() {
    use std::sync::Once;

    use block2::RcBlock;
    use objc2::runtime::AnyClass;
    use objc2::{msg_send, sel};

    const LEFT_MOUSE_UP: usize = 2;
    const KEY_DOWN: usize = 10;
    const RETURN_KEY: u16 = 36;
    const ENTER_KEY: u16 = 76;
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let Some(class) = AnyClass::get(c"NSEvent") else {
            return;
        };
        if !class
            .metaclass()
            .responds_to(sel!(addLocalMonitorForEventsMatchingMask:handler:))
        {
            return;
        }
        let handler = RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
            if let Some(seen) = unsafe { event.as_ref() } {
                let kind: usize = unsafe { msg_send![seen, type] };
                if kind == LEFT_MOUSE_UP {
                    note_native_input(seen, true);
                } else if kind == KEY_DOWN {
                    let code: u16 = unsafe { msg_send![seen, keyCode] };
                    if code == RETURN_KEY || code == ENTER_KEY {
                        note_native_input(seen, false);
                    }
                }
            }
            event
        });
        let mask: u64 = (1 << LEFT_MOUSE_UP) | (1 << KEY_DOWN);
        let monitor: *mut AnyObject = unsafe {
            msg_send![class, addLocalMonitorForEventsMatchingMask: mask, handler: &*handler]
        };
        if !monitor.is_null() {
            let _: *mut AnyObject = unsafe { msg_send![monitor, retain] };
        }
        std::mem::forget(handler);
    });
}

#[cfg(any(not(target_os = "macos"), test))]
fn install_monitor() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_armed_pick_consumes_only_its_confirmation() {
        let mut state = Confirmation::default();
        let first = state.arm();
        assert_eq!(state.take(first), Some(false));
        assert_eq!(state.take(first), None);

        let older = state.arm();
        let current = state.arm();
        state.input = true;
        assert_eq!(state.take(older), None);
        assert_eq!(state.take(current), Some(true));
        assert_eq!(state.take(current), None);
    }
}
