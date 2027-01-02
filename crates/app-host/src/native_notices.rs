use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use engine::NativeViewHandle;
use gpui_platform::NativeViewNotice;
use serde_json::Value;

type Listener = Rc<dyn Fn(NativeViewNotice)>;

thread_local! {
    static PENDING: RefCell<VecDeque<NativeViewNotice>> = const { RefCell::new(VecDeque::new()) };
    static DELIVERING: Cell<bool> = const { Cell::new(false) };
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
    static HELD: RefCell<VecDeque<NativeViewNotice>> = const { RefCell::new(VecDeque::new()) };
    static DRAWING: Cell<bool> = const { Cell::new(false) };
    static HOLDING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn listen(listener: Listener) -> bool {
    LISTENER.replace(Some(listener)).is_none()
}

pub(crate) fn listening() -> bool {
    LISTENER.with_borrow(Option::is_some)
}

pub(crate) fn stop_listening() {
    PENDING.take();
    HOLDING.set(false);
    HELD.take();
    drop(LISTENER.take());
}

pub(crate) fn queue(notice: NativeViewNotice) {
    PENDING.with_borrow_mut(|pending| pending.push_back(notice));
}

pub(crate) fn deliver_pending() {
    while let Some(notice) = PENDING.with_borrow_mut(VecDeque::pop_front) {
        take(notice);
    }
}

fn take(notice: NativeViewNotice) {
    let holding = HOLDING.replace(true);
    if let NativeViewNotice::Gone(page) = notice {
        HELD.with_borrow_mut(|held| held.retain(|held| page_of(held) != page));
        guarded(|| {
            app::hosted_desktop::page_view_gone(NativeViewHandle(page as usize as *mut c_void));
        });
        tell(notice);
    } else if !matches!(notice, NativeViewNotice::PointerLock(..))
        && (DRAWING.get()
            || holding
            || DELIVERING.get()
            || HELD.with_borrow(|held| !held.is_empty()))
    {
        HELD.with_borrow_mut(|held| held.push_back(notice));
    } else {
        tell(notice);
    }
}

pub(crate) fn start_a_turn() {
    HOLDING.set(false);
    deliver_held();
}

pub(crate) fn deliver_held() {
    for _ in 0..HELD.with_borrow(VecDeque::len) {
        let Some(notice) = HELD.with_borrow_mut(VecDeque::pop_front) else {
            return;
        };
        tell(notice);
    }
}

pub(crate) fn settle_for_drawing(ask: impl FnOnce()) {
    let drawing = DRAWING.replace(true);
    ask();
    DRAWING.set(drawing);
}

fn tell(notice: NativeViewNotice) {
    if let Some(listener) = LISTENER.with_borrow(Clone::clone) {
        let delivering = DELIVERING.replace(true);
        guarded(|| listener(notice));
        DELIVERING.set(delivering);
    }
}

fn guarded(act: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(act)).is_err() {
        log::error!("a GPUI native view notice panicked on the engine's loop");
    }
}

fn page_of(notice: &NativeViewNotice) -> u64 {
    match *notice {
        NativeViewNotice::Focused(page)
        | NativeViewNotice::Gone(page)
        | NativeViewNotice::Committed(page, _)
        | NativeViewNotice::PointerLock(page, _) => page,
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
        "pointer_locked" => Some(NativeViewNotice::PointerLock(page, true)),
        "pointer_unlocked" => Some(NativeViewNotice::PointerLock(page, false)),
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
