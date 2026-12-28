use std::cell::Cell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnableMenuItem, GWL_STYLE, GetSystemMenu, GetWindowLongW, GetWindowRect, IsWindow, MF_ENABLED,
    MF_GRAYED, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE, TPM_RETURNCMD,
    TrackPopupMenu, WM_SYSCHAR, WM_SYSCOMMAND, WS_CAPTION, WS_MAXIMIZE, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

use super::{KEYBOARD, Route, hosted_page_owner, watched_by};

thread_local! {
    pub(super) static WINDOW_MENU_OPEN: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn window_menu_items(style: u32) -> [(u32, bool); 5] {
    let has = |bit: u32| style & bit != 0;
    let maximized = has(WS_MAXIMIZE);
    [
        (SC_RESTORE, maximized),
        (SC_MOVE, !maximized),
        (SC_SIZE, has(WS_THICKFRAME) && !maximized),
        (SC_MINIMIZE, has(WS_MINIMIZEBOX)),
        (SC_MAXIMIZE, has(WS_MAXIMIZEBOX) && !maximized),
    ]
}

pub(super) fn track_window_menu(owner: HWND) {
    let style = unsafe { GetWindowLongW(owner, GWL_STYLE) } as u32;
    let menu = unsafe { GetSystemMenu(owner, 0) };
    if style & WS_SYSMENU == 0 || menu.is_null() {
        return;
    }
    for (command, enabled) in window_menu_items(style) {
        let state = if enabled { MF_ENABLED } else { MF_GRAYED };
        unsafe { EnableMenuItem(menu, command, state) };
    }
    let (mut frame, mut bounds) = (RECT::default(), RECT::default());
    let command = unsafe {
        AdjustWindowRectExForDpi(&mut frame, style | WS_CAPTION, 0, 0, GetDpiForWindow(owner));
        GetWindowRect(owner, &mut bounds);
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD,
            bounds.left - frame.left,
            bounds.top - frame.top,
            0,
            owner,
            std::ptr::null(),
        )
    };
    if command != 0 && unsafe { IsWindow(owner) } != 0 {
        unsafe { PostMessageW(owner, WM_SYSCOMMAND, command as WPARAM, 0) };
    }
}

pub(super) fn window_menu_key(
    message: u32,
    target: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<Route> {
    let alt_held = lparam & (1 << 29) != 0;
    if message != WM_SYSCHAR || wparam != usize::from(VK_SPACE) || !alt_held {
        return None;
    }
    let owner = hosted_page_owner(target)?;
    let (_, cx) = watched_by(owner)?;
    let repeat = lparam & (1 << 30) != 0;
    if !repeat {
        crate::counted::spawn_from(&cx, async move |_| {
            let keyboard = KEYBOARD.get();
            let page_has_keyboard = hosted_page_owner((keyboard.holder)()) == Some(owner);
            if page_has_keyboard && !WINDOW_MENU_OPEN.replace(true) {
                (keyboard.window_menu)(owner as HWND);
                WINDOW_MENU_OPEN.set(false);
            }
        })
        .detach();
    }
    Some(Route::Drop)
}
