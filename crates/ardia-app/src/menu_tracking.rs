use std::sync::Arc;
use std::sync::atomic::Ordering;

use ardia_ui::host_data::HostTopics;

use crate::coordinator::AppCoordinator;

pub fn install(coordinator: &Arc<AppCoordinator>) {
    let weak = Arc::downgrade(coordinator);
    observe("NSMenuDidBeginTrackingNotification", move || {
        if let Some(coordinator) = weak.upgrade() {
            coordinator.native_menu_open.store(true, Ordering::Release);
        }
    });
    let weak = Arc::downgrade(coordinator);
    observe("NSMenuDidEndTrackingNotification", move || {
        if let Some(coordinator) = weak.upgrade() {
            coordinator.native_menu_open.store(false, Ordering::Release);
            coordinator.signal.emit(HostTopics::MENU_CLOSED);
        }
    });
}

#[cfg(target_os = "macos")]
pub fn switcher_keys_held(binding: ardia_state::shortcuts::Modifiers) -> bool {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};
    let flags = NSEvent::modifierFlags_class();
    ardia_ui::sidebar::tab_switcher::keys_held(
        binding,
        flags.contains(NSEventModifierFlags::Control),
        flags.contains(NSEventModifierFlags::Command),
        flags.contains(NSEventModifierFlags::Option),
    )
}

#[cfg(not(target_os = "macos"))]
pub fn switcher_keys_held(_binding: ardia_state::shortcuts::Modifiers) -> bool {
    true
}

#[cfg(target_os = "macos")]
fn observe(notification: &str, handler: impl Fn() + 'static) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    unsafe {
        let center: Option<Retained<AnyObject>> =
            msg_send![class!(NSNotificationCenter), defaultCenter];
        let queue: Option<Retained<AnyObject>> = msg_send![class!(NSOperationQueue), mainQueue];
        let (Some(center), Some(queue)) = (center, queue) else {
            return;
        };
        let block = RcBlock::new(move |_: NonNull<AnyObject>| handler());
        let name = NSString::from_str(notification);
        let nothing: *const AnyObject = std::ptr::null();
        let observer: Option<Retained<AnyObject>> = msg_send![
            &*center,
            addObserverForName: &*name,
            object: nothing,
            queue: &*queue,
            usingBlock: &*block
        ];
        std::mem::forget(observer);
        std::mem::forget(block);
    }
}

#[cfg(not(target_os = "macos"))]
fn observe(_notification: &str, _handler: impl Fn() + 'static) {}
