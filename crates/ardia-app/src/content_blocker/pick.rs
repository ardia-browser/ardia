use std::cell::RefCell;

use ardia_engine::NativeViewHandle;
use serde_json::Value;

#[cfg(all(target_os = "macos", not(test)))]
use objc2::rc::{Retained, Weak};
#[cfg(all(target_os = "macos", not(test)))]
use objc2_app_kit::NSView;

#[cfg(any(target_os = "macos", test))]
struct NativeInput {
    kind: &'static str,
    timestamp_ms: f64,
    observed: std::time::Instant,
}

#[cfg(any(target_os = "macos", test))]
impl NativeInput {
    fn matches(&self, result: &Value) -> bool {
        self.observed.elapsed() < std::time::Duration::from_secs(2)
            && result.get("input").and_then(Value::as_str) == Some(self.kind)
            && result
                .get("inputTime")
                .and_then(Value::as_f64)
                .is_some_and(|time| (time - self.timestamp_ms).abs() <= 12.0)
    }
}

#[derive(Default)]
struct Confirmation {
    generation: u64,
    active: Option<u64>,
    #[cfg(all(target_os = "macos", not(test)))]
    page: Option<Weak<NSView>>,
    #[cfg(all(target_os = "macos", not(test)))]
    input: Option<NativeInput>,
    #[cfg(all(target_os = "macos", not(test)))]
    left_press: bool,
}

impl Confirmation {
    fn arm(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.active = Some(self.generation);
        self.generation
    }

    fn take(&mut self, generation: u64, result: Option<&Value>) -> bool {
        if self.active != Some(generation) {
            return false;
        }
        self.active = None;
        #[cfg(all(target_os = "macos", not(test)))]
        {
            gpui_macos::observe_native_view_input(None);
            self.page = None;
            self.input
                .take()
                .zip(result)
                .is_some_and(|(input, result)| input.matches(result))
        }
        #[cfg(any(not(target_os = "macos"), test))]
        {
            let _ = result;
            true
        }
    }
}

thread_local! {
    static CONFIRMATION: RefCell<Confirmation> = RefCell::new(Confirmation::default());
}

pub fn arm(page: Option<NativeViewHandle>) -> u64 {
    CONFIRMATION.with(|current| {
        let mut current = current.borrow_mut();
        #[cfg(all(target_os = "macos", not(test)))]
        {
            gpui_macos::observe_native_view_input(Some(note_native_input));
            current.input = None;
            current.left_press = false;
            current.page = page.and_then(|page| {
                objc2::MainThreadMarker::new()?;
                let view = unsafe { Retained::retain(page.0.cast::<NSView>()) }?;
                Some(Weak::from_retained(&view))
            });
        }
        #[cfg(any(not(target_os = "macos"), test))]
        let _ = page;
        current.arm()
    })
}

pub fn take(generation: u64, result: Option<&Value>) -> bool {
    CONFIRMATION.with(|current| current.borrow_mut().take(generation, result))
}

#[cfg(all(target_os = "macos", not(test)))]
fn note_native_input(view: Option<&NSView>, event: &objc2::runtime::AnyObject) {
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    use objc2::{class, msg_send};
    use objc2_app_kit::NSEventType;

    let event_type: NSEventType = unsafe { msg_send![event, type] };
    CONFIRMATION.with(|current| {
        let mut current = current.borrow_mut();
        let page = current.page.as_ref().and_then(Weak::load);
        let same_page = page
            .as_deref()
            .zip(view)
            .is_some_and(|(page, view)| std::ptr::eq(page, view));
        let kind = match event_type {
            NSEventType::LeftMouseDown => {
                current.left_press = same_page;
                return;
            }
            NSEventType::LeftMouseUp => {
                let pressed = std::mem::take(&mut current.left_press);
                if !pressed || !same_page {
                    return;
                }
                "click"
            }
            NSEventType::KeyDown if same_page => {
                let code: u16 = unsafe { msg_send![event, keyCode] };
                if !matches!(code, 36 | 76) {
                    return;
                }
                "return"
            }
            _ => return,
        };
        let Ok(wall) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return;
        };
        let (uptime, timestamp): (f64, f64) = unsafe {
            let process_info: *mut objc2::runtime::AnyObject =
                msg_send![class!(NSProcessInfo), processInfo];
            (
                msg_send![process_info, systemUptime],
                msg_send![event, timestamp],
            )
        };
        current.input = Some(NativeInput {
            kind,
            timestamp_ms: (wall.as_secs_f64() + timestamp - uptime) * 1000.0,
            observed: Instant::now(),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_matches_the_reported_input_and_its_time() {
        use serde_json::json;
        use std::time::{Duration, Instant};

        let now = Instant::now();
        let input = NativeInput {
            kind: "click",
            timestamp_ms: 1000.0,
            observed: now,
        };
        let reply = json!({"input":"click", "inputTime":1000.2});
        assert!(input.matches(&reply));
        assert!(!input.matches(&json!({"input":"return", "inputTime":1000.2})));
        assert!(!input.matches(&json!({"input":"click", "inputTime":900})));
        let expired = NativeInput {
            observed: now - Duration::from_secs(3),
            ..input
        };
        assert!(!expired.matches(&reply));
    }

    #[test]
    fn an_armed_pick_consumes_only_its_confirmation() {
        let mut state = Confirmation::default();
        let first = state.arm();
        assert!(state.take(first, None));
        assert!(!state.take(first, None));

        let older = state.arm();
        let current = state.arm();
        assert!(!state.take(older, None));
        assert!(state.take(current, None));
        assert!(!state.take(current, None));
    }
}
