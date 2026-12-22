use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use ardia_engine::NativeViewHandle;
use gpui_platform::NativeViewNotice;
use serde_json::Value;

type Listener = Rc<dyn Fn(NativeViewNotice)>;

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

pub(crate) fn listen(listener: Listener) -> bool {
    LISTENER.replace(Some(listener)).is_none()
}

pub(crate) fn listening() -> bool {
    LISTENER.with_borrow(Option::is_some)
}

pub(crate) fn stop_listening() {
    drop(LISTENER.take());
}

pub(crate) fn tell(notice: NativeViewNotice) {
    if let NativeViewNotice::Gone(page) = notice {
        guarded(|| {
            ardia_app::hosted_desktop::page_view_gone(NativeViewHandle(
                page as usize as *mut c_void,
            ));
        });
    }
    if let Some(listener) = LISTENER.with_borrow(Clone::clone) {
        guarded(|| listener(notice));
    }
}

fn guarded(act: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(act)).is_err() {
        log::error!("a GPUI native view notice panicked on the engine's loop");
    }
}

pub(crate) fn parse_notice(json: &str) -> Option<NativeViewNotice> {
    let value: Value = serde_json::from_str(json).ok()?;
    let page = value.get("page")?.as_str()?.parse::<u64>().ok()?;
    if page == 0 {
        return None;
    }
    match value.get("event")?.as_str()? {
        "focused" => Some(NativeViewNotice::Focused(page)),
        "gone" => Some(NativeViewNotice::Gone(page)),
        "committed" => value
            .get("seq")?
            .as_str()?
            .parse::<u64>()
            .ok()
            .filter(|seq| *seq != 0)
            .map(|seq| NativeViewNotice::Committed(page, seq)),
        _ => None,
    }
}

pub(crate) fn notice_watch_ended(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .is_none_or(|value| value.get("error").is_some())
}
