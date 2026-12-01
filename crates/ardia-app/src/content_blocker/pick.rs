use std::cell::RefCell;

#[cfg(any(target_os = "macos", test))]
use std::collections::VecDeque;

use ardia_engine::NativeViewHandle;
use serde_json::Value;

#[cfg(all(target_os = "macos", not(test)))]
use objc2::rc::{Retained, Weak};
#[cfg(all(target_os = "macos", not(test)))]
use objc2_app_kit::NSView;

#[cfg(any(target_os = "macos", test))]
struct NativeInput {
    kind: &'static str,
    timestamp: f64,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct RecentInputs(VecDeque<NativeInput>);

#[cfg(any(target_os = "macos", test))]
impl RecentInputs {
    fn note(&mut self, input: NativeInput) {
        if self.0.len() == 32 {
            self.0.pop_front();
        }
        self.0.push_back(input);
    }

    fn confirm(&mut self, result: &Value, uptime: f64) -> bool {
        let Some(kind) = result.get("input").and_then(Value::as_str) else {
            return false;
        };
        let Some(page_age) = result.get("inputAgeMs").and_then(Value::as_f64) else {
            return false;
        };
        let matched = self.0.iter().rposition(|input| {
            let native_age = (uptime - input.timestamp) * 1000.0;
            input.kind == kind
                && (0.0..2000.0).contains(&native_age)
                && (0.0..2000.0).contains(&page_age)
                && (-5.0..250.0).contains(&(native_age - page_age))
        });
        matched.and_then(|matched| self.0.remove(matched)).is_some()
    }
}

#[derive(Default)]
struct Confirmation {
    generation: u64,
    active: Option<u64>,
    #[cfg(all(target_os = "macos", not(test)))]
    page: Option<Weak<NSView>>,
    #[cfg(all(target_os = "macos", not(test)))]
    inputs: RecentInputs,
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
            let mut inputs = std::mem::take(&mut self.inputs);
            result.is_some_and(|result| inputs.confirm(result, uptime()))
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
            current.inputs = RecentInputs::default();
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
    use objc2::msg_send;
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
        let timestamp: f64 = unsafe { msg_send![event, timestamp] };
        current.inputs.note(NativeInput { kind, timestamp });
    });
}

#[cfg(all(target_os = "macos", not(test)))]
fn uptime() -> f64 {
    use objc2::{class, msg_send};

    unsafe {
        let process_info: *mut objc2::runtime::AnyObject =
            msg_send![class!(NSProcessInfo), processInfo];
        msg_send![process_info, systemUptime]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_more_recent_input_does_not_discard_the_matching_one() {
        use serde_json::json;

        let mut inputs = RecentInputs::default();
        inputs.note(NativeInput {
            kind: "click",
            timestamp: 12.0,
        });
        inputs.note(NativeInput {
            kind: "return",
            timestamp: 12.03,
        });
        let click = json!({"input":"click", "inputAgeMs":27.0});
        let key = json!({"input":"return", "inputAgeMs":1.0});
        assert!(inputs.confirm(&click, 12.05));
        assert!(!inputs.confirm(&click, 12.05));
        assert!(inputs.confirm(&key, 12.05));
    }

    #[test]
    fn confirmation_rejects_expired_and_incompatible_native_input() {
        use serde_json::json;

        let mut inputs = RecentInputs::default();
        inputs.note(NativeInput {
            kind: "click",
            timestamp: 12.0,
        });
        let click = json!({"input":"click", "inputAgeMs":30.0});
        assert!(!inputs.confirm(&click, 12.003));
        assert!(!inputs.confirm(&click, 12.4));
        assert!(!inputs.confirm(&click, 15.0));
        assert!(inputs.confirm(&click, 12.04));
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
