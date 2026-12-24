use std::ptr::NonNull;
use std::sync::Once;

use block2::RcBlock;
use objc2::runtime::AnyObject;

use crate::note_center::{Center, Queue, center, observe_on};

pub(super) fn observe_app() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Some(center) = center(Center::App) {
            observe(&center);
        }
    });
}

pub(super) fn observe(center: &AnyObject) {
    let block = RcBlock::new(|_: NonNull<AnyObject>| super::check_pointer());
    std::mem::forget(observe_on(
        center,
        "NSApplicationDidResignActiveNotification",
        None,
        Queue::Posting,
        &block,
    ));
}
