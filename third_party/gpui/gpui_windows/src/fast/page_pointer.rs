use std::cell::Cell;

use gpui_util::ResultExt as _;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Controls::WM_MOUSELEAVE,
        WindowsAndMessaging::{
            CallNextHookEx, GA_PARENT, GetAncestor, GetClassNameW, HC_ACTION, MSG, PM_REMOVE,
            PostMessageW, SetWindowsHookExW, WH_GETMESSAGE, WM_MOUSEMOVE,
        },
    },
};

use crate::{NATIVE_VIEW_HOST_CLASS_NAME, WM_GPUI_PAGE_POINTER};

#[derive(Clone, Copy, Default, PartialEq)]
struct Over {
    page: HWND,
    window: HWND,
}

thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static OVER: Cell<Over> = const {
        Cell::new(Over { page: HWND(std::ptr::null_mut()), window: HWND(std::ptr::null_mut()) })
    };
}

pub(crate) fn watch() {
    if WATCHING.get() {
        return;
    }
    let hook = unsafe {
        SetWindowsHookExW(
            WH_GETMESSAGE,
            Some(message_hook),
            None,
            GetCurrentThreadId(),
        )
    };
    WATCHING.set(hook.log_err().is_some());
}

unsafe extern "system" fn message_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 == PM_REMOVE.0 as usize && lparam.0 != 0 {
        let message = unsafe { std::ptr::read_unaligned(lparam.0 as *const MSG) };
        match message.message {
            WM_MOUSEMOVE => moved_over(message.hwnd),
            WM_MOUSELEAVE => left(message.hwnd),
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn moved_over(page: HWND) {
    if OVER.get().page == page {
        return;
    }
    let window = window_hosting(page);
    OVER.set(Over {
        page,
        window: window.unwrap_or_default(),
    });
    if let Some(window) = window {
        tell(window, page);
    }
}

fn left(page: HWND) {
    if OVER.get().page != page {
        return;
    }
    let window = OVER.replace(Over::default()).window;
    if !window.is_invalid() {
        tell(window, HWND::default());
    }
}

fn tell(window: HWND, page: HWND) {
    unsafe {
        PostMessageW(
            Some(window),
            WM_GPUI_PAGE_POINTER,
            WPARAM(page.0 as usize),
            LPARAM(0),
        )
    }
    .log_err();
}

fn window_hosting(page: HWND) -> Option<HWND> {
    let parent = |window: HWND| {
        let parent = unsafe { GetAncestor(window, GA_PARENT) };
        (!parent.is_invalid()).then_some(parent)
    };
    std::iter::successors(parent(page), |window| parent(*window))
        .find(|window| is_native_view_host(*window))
        .and_then(parent)
}

fn is_native_view_host(window: HWND) -> bool {
    let mut name = [0u16; 64];
    let length = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    name[..length] == *unsafe { NATIVE_VIEW_HOST_CLASS_NAME.as_wide() }
}
