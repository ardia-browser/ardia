use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use engine::NativeWindowHandle;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;

use crate::acted_full_screen::{self, SpaceBehavior};
use crate::counted::main_queue::later_on_main;
use crate::counted::token;
use crate::little_space::{
    CloseOutcome, SPACE_SWITCH_RETRY_MS, SPACE_SWITCH_TIMEOUT_MS, SpaceSwitchMachine, SwitchOutcome,
};
use crate::main_thread::mac::{app, app_active, on_main_thread};
use crate::note_center::{self, Center, Queue};

#[derive(Default)]
struct SwitchHost {
    machine: SpaceSwitchMachine<usize>,
    windows: HashMap<usize, Weak<AnyObject>>,
    observers: Vec<(Center, Retained<AnyObject>)>,
}

thread_local! {
    static SWITCH: RefCell<SwitchHost> = RefCell::new(SwitchHost::default());
}

fn with<T>(body: impl FnOnce(&mut SwitchHost) -> T) -> Option<T> {
    SWITCH
        .try_with(|host| host.try_borrow_mut().ok().map(|mut host| body(&mut host)))
        .ok()
        .flatten()
}

fn clear_observers(observers: Vec<(Center, Retained<AnyObject>)>) {
    for (which, observer) in observers {
        if let Some(center) = note_center::center(which) {
            unsafe {
                let _: () = msg_send![&*center, removeObserver: &*observer];
            }
        }
    }
}

fn take_observers_and_prune() -> Vec<(Center, Retained<AnyObject>)> {
    with(|host| {
        if host.machine.active().is_none() {
            host.windows.clear();
        }
        std::mem::take(&mut host.observers)
    })
    .unwrap_or_default()
}

fn load_window(key: usize) -> Option<Retained<AnyObject>> {
    with(|host| host.windows.get(&key).and_then(Weak::load)).flatten()
}

fn load_windows(keys: Vec<usize>) -> Vec<Retained<AnyObject>> {
    keys.into_iter().filter_map(load_window).collect()
}

fn retain_window(handle: NativeWindowHandle) -> Option<Retained<AnyObject>> {
    if !acted_full_screen::plausible_object(handle) {
        return None;
    }
    unsafe { Retained::retain(handle.0.cast::<AnyObject>()) }
}

fn unhide_if_needed() {
    let app = app();
    if app.is_null() {
        return;
    }
    let hidden: bool = unsafe { msg_send![app, isHidden] };
    if hidden {
        unsafe {
            let _: () = msg_send![app, unhideWithoutActivation];
        }
    }
}

fn start_space_switch(destination: &AnyObject) -> bool {
    unhide_if_needed();
    let handle = NativeWindowHandle(std::ptr::from_ref(destination).cast_mut().cast());
    if !engine::macos::platform::bring_window_forward(handle) {
        return false;
    }
    unsafe {
        let _: () = msg_send![destination, orderFront: std::ptr::null_mut::<AnyObject>()];
    }
    true
}

fn focus_little(little: &AnyObject) {
    let handle = NativeWindowHandle(std::ptr::from_ref(little).cast_mut().cast());
    acted_full_screen::join_full_screen_spaces(handle, SpaceBehavior::AuxiliaryOnly);
    let visible: bool = unsafe { msg_send![little, isVisible] };
    if !visible {
        let content: *mut AnyObject = unsafe { msg_send![little, contentView] };
        if !content.is_null() {
            unsafe {
                let _: () = msg_send![content, setNeedsDisplay: true];
            }
        }
    }
    if !app_active() && !engine::macos::platform::bring_window_forward(handle) {
        let app = app();
        if !app.is_null() {
            unsafe {
                let _: () = msg_send![app, activateIgnoringOtherApps: true];
            }
        }
    }
    engine::macos::platform::show_in_front_with_keyboard(handle);
}

fn order_deferred(winner: &AnyObject, deferred: &[Retained<AnyObject>]) {
    let winner_number: isize = unsafe { msg_send![winner, windowNumber] };
    if winner_number <= 0 {
        return;
    }
    for other in deferred {
        if Retained::as_ptr(other) == std::ptr::from_ref(winner) {
            continue;
        }
        let visible: bool = unsafe { msg_send![&**other, isVisible] };
        if visible {
            continue;
        }
        let handle = NativeWindowHandle(Retained::as_ptr(other).cast_mut().cast());
        acted_full_screen::join_full_screen_spaces(handle, SpaceBehavior::AuxiliaryOnly);
        unsafe {
            let _: () = msg_send![&**other, orderWindow: -1isize, relativeTo: winner_number];
        }
    }
}

fn order_inactive_survivors(survivors: &[Retained<AnyObject>]) {
    for window in survivors {
        let visible: bool = unsafe { msg_send![&**window, isVisible] };
        if visible {
            continue;
        }
        let handle = NativeWindowHandle(Retained::as_ptr(window).cast_mut().cast());
        acted_full_screen::join_full_screen_spaces(handle, SpaceBehavior::StayOnDesktop);
        unsafe {
            let _: () = msg_send![&**window, orderBack: std::ptr::null_mut::<AnyObject>()];
        }
    }
}

fn resolve_outcome(outcome: SwitchOutcome<usize>) {
    match outcome {
        SwitchOutcome::Ignore => {}
        SwitchOutcome::Cancel { survivors } => {
            let survivors = load_windows(survivors);
            clear_observers(take_observers_and_prune());
            order_inactive_survivors(&survivors);
        }
        SwitchOutcome::Complete { winner, deferred }
        | SwitchOutcome::FallbackFocus { winner, deferred } => {
            let winner = load_window(winner);
            let deferred = load_windows(deferred);
            clear_observers(take_observers_and_prune());
            if let Some(winner) = winner {
                focus_little(&winner);
                order_deferred(&winner, &deferred);
            } else {
                order_inactive_survivors(&deferred);
            }
        }
        SwitchOutcome::Retry {
            destination,
            generation,
        } => {
            let Some(dest) = load_window(destination) else {
                handle_window_closed(destination);
                return;
            };
            if start_space_switch(&dest) {
                let on_active: bool = unsafe { msg_send![&*dest, isOnActiveSpace] };
                if on_active {
                    let outcome = with(|host| host.machine.on_space_changed(generation, true))
                        .unwrap_or(SwitchOutcome::Ignore);
                    resolve_outcome(outcome);
                    return;
                }
            }
            later_on_main(
                token(),
                Duration::from_millis(SPACE_SWITCH_RETRY_MS),
                move || handle_timeout(generation),
            );
        }
    }
}

fn handle_window_closed(key: usize) {
    let outcome = with(|host| {
        if !host.windows.contains_key(&key) {
            return CloseOutcome::Ignore;
        }
        host.windows.remove(&key);
        host.machine.on_window_closed(key)
    })
    .unwrap_or(CloseOutcome::Ignore);
    if let CloseOutcome::Cancel { survivors } = outcome {
        let survivors = load_windows(survivors);
        clear_observers(take_observers_and_prune());
        order_inactive_survivors(&survivors);
    }
}

fn handle_user_departed(generation: Option<u64>) {
    let Some(survivors) = with(|host| host.machine.on_user_departed(generation)).flatten() else {
        return;
    };
    let survivors = load_windows(survivors);
    clear_observers(take_observers_and_prune());
    order_inactive_survivors(&survivors);
}

fn handle_space_changed(generation: u64) {
    let dest_key = with(|host| {
        host.machine
            .active()
            .filter(|active| active.generation == generation)
            .map(|active| active.destination)
    })
    .flatten();
    let Some(dest_key) = dest_key else {
        return;
    };
    let Some(dest) = load_window(dest_key) else {
        handle_window_closed(dest_key);
        return;
    };
    let on_active: bool = unsafe { msg_send![&*dest, isOnActiveSpace] };
    let outcome = with(|host| host.machine.on_space_changed(generation, on_active))
        .unwrap_or(SwitchOutcome::Ignore);
    resolve_outcome(outcome);
}

fn handle_timeout(generation: u64) {
    let dest_key = with(|host| {
        host.machine
            .active()
            .filter(|active| active.generation == generation)
            .map(|active| active.destination)
    })
    .flatten();
    let Some(dest_key) = dest_key else {
        return;
    };
    let Some(dest) = load_window(dest_key) else {
        handle_window_closed(dest_key);
        return;
    };
    let on_active: bool = unsafe { msg_send![&*dest, isOnActiveSpace] };
    let outcome = with(|host| host.machine.on_timeout(generation, app_active(), on_active))
        .unwrap_or(SwitchOutcome::Ignore);
    resolve_outcome(outcome);
}

fn install_observers(generation: u64) {
    let mut tokens = Vec::new();
    if let Some(app_center) = note_center::center(Center::App) {
        let close_any = RcBlock::new(move |note: NonNull<AnyObject>| {
            let object: *mut AnyObject = unsafe { msg_send![note.as_ref(), object] };
            if !object.is_null() {
                handle_window_closed(object as usize);
            }
        });
        if let Some(tok) = note_center::observe_on(
            &app_center,
            "NSWindowWillCloseNotification",
            None,
            Queue::Posting,
            &close_any,
        ) {
            tokens.push((Center::App, tok));
        }
        let app_obj = unsafe { app().as_ref() };
        let resign = RcBlock::new(move |_: NonNull<AnyObject>| {
            handle_user_departed(Some(generation));
        });
        if let Some(tok) = note_center::observe_on(
            &app_center,
            "NSApplicationDidResignActiveNotification",
            app_obj,
            Queue::Posting,
            &resign,
        ) {
            tokens.push((Center::App, tok));
        }
    }
    if let Some(ws_center) = note_center::center(Center::Workspace) {
        let current_app: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSRunningApplication), currentApplication] };
        let activated = RcBlock::new(move |note: NonNull<AnyObject>| {
            let user_info: *mut AnyObject = unsafe { msg_send![note.as_ref(), userInfo] };
            if user_info.is_null() {
                return;
            }
            let key = NSString::from_str("NSWorkspaceApplicationKey");
            let other: *mut AnyObject = unsafe { msg_send![user_info, objectForKey: &*key] };
            if other.is_null() {
                return;
            }
            let same = current_app
                .as_ref()
                .is_some_and(|current| unsafe { msg_send![other, isEqual: &**current] });
            if !same {
                handle_user_departed(Some(generation));
            }
        });
        if let Some(tok) = note_center::observe_on(
            &ws_center,
            "NSWorkspaceDidActivateApplicationNotification",
            None,
            Queue::Main,
            &activated,
        ) {
            tokens.push((Center::Workspace, tok));
        }
        let space = RcBlock::new(move |_: NonNull<AnyObject>| handle_space_changed(generation));
        if let Some(tok) = note_center::observe_on(
            &ws_center,
            "NSWorkspaceActiveSpaceDidChangeNotification",
            None,
            Queue::Main,
            &space,
        ) {
            tokens.push((Center::Workspace, tok));
        }
    }
    let old = with(|host| std::mem::replace(&mut host.observers, tokens)).unwrap_or_default();
    clear_observers(old);
}

pub fn target_for(
    coordinator: &crate::coordinator::AppCoordinator,
    excluding: &state::WindowId,
) -> crate::little_space::SpaceTarget<NativeWindowHandle> {
    use state::windows::WindowKind;

    if !on_main_thread() {
        return crate::little_space::SpaceTarget::None;
    }
    let state = coordinator.shown_state();
    let app_obj: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    let app_hidden = !app_obj.is_null() && unsafe { msg_send![app_obj, isHidden] };
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for id in state.focus_order.iter().chain(state.window_order.iter()) {
        if id == excluding || !seen.insert(id) {
            continue;
        }
        let eligible = state
            .window(id.as_str())
            .is_some_and(|w| matches!(w.kind, WindowKind::Main | WindowKind::Incognito));
        if !eligible || !coordinator.steady_browser_window(id) {
            continue;
        }
        let Some(raw) = coordinator.native_of_window(id) else {
            continue;
        };
        let handle = NativeWindowHandle(raw as *mut std::ffi::c_void);
        if !acted_full_screen::plausible_object(handle) {
            continue;
        }
        let window = handle.0.cast::<AnyObject>();
        let (visible, miniaturized, on_active_space) = unsafe {
            (
                msg_send![window, isVisible],
                msg_send![window, isMiniaturized],
                msg_send![window, isOnActiveSpace],
            )
        };
        candidates.push(crate::little_space::SpaceCandidate {
            handle,
            visible,
            miniaturized,
            on_active_space,
        });
    }
    crate::little_space::pick_browser_space_target(app_hidden, &candidates)
}

pub fn retarget_or_cancel(window: Option<NativeWindowHandle>) -> bool {
    let key = window
        .filter(|handle| acted_full_screen::plausible_object(*handle))
        .map(|handle| handle.0 as usize);
    match with(|host| host.machine.retarget_focus(key)) {
        Some(Ok(())) => true,
        Some(Err(survivors)) if !survivors.is_empty() => {
            resolve_outcome(SwitchOutcome::Cancel { survivors });
            false
        }
        _ => false,
    }
}

pub fn switch_to_space(
    little_handle: NativeWindowHandle,
    destination_handle: Option<NativeWindowHandle>,
    as_deferred: bool,
    background: bool,
) -> bool {
    if background || !on_main_thread() {
        return false;
    }
    let Some(little) = retain_window(little_handle) else {
        return false;
    };
    acted_full_screen::join_full_screen_spaces(little_handle, SpaceBehavior::AuxiliaryOnly);
    let little_key = Retained::as_ptr(&little) as usize;
    if as_deferred {
        let enrolled = with(|host| {
            if host.machine.defer_into_active(little_key) {
                host.windows
                    .insert(little_key, Weak::from_retained(&little));
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
        if enrolled {
            return true;
        }
    }
    let destination = destination_handle
        .filter(|dest| dest.0 != little_handle.0)
        .and_then(retain_window);
    let Some(destination) = destination else {
        let survivors = with(|host| host.machine.finish_without_destination(little_key))
            .map(load_windows)
            .unwrap_or_default();
        clear_observers(take_observers_and_prune());
        unhide_if_needed();
        focus_little(&little);
        order_deferred(&little, &survivors);
        return true;
    };
    if !start_space_switch(&destination) {
        let survivors = with(|host| host.machine.finish_without_destination(little_key))
            .map(load_windows)
            .unwrap_or_default();
        clear_observers(take_observers_and_prune());
        if app_active() {
            focus_little(&little);
            order_deferred(&little, &survivors);
        } else {
            order_inactive_survivors(std::slice::from_ref(&little));
            order_inactive_survivors(&survivors);
        }
        return true;
    }
    let dest_key = Retained::as_ptr(&destination) as usize;
    let generation = with(|host| {
        host.windows
            .insert(little_key, Weak::from_retained(&little));
        host.windows
            .insert(dest_key, Weak::from_retained(&destination));
        host.machine.begin(little_key, dest_key)
    });
    let Some(generation) = generation else {
        return false;
    };
    let on_active: bool = unsafe { msg_send![&*destination, isOnActiveSpace] };
    if on_active {
        let outcome = with(|host| host.machine.on_space_changed(generation, true))
            .unwrap_or(SwitchOutcome::Ignore);
        resolve_outcome(outcome);
        return true;
    }
    install_observers(generation);
    later_on_main(
        token(),
        Duration::from_millis(SPACE_SWITCH_TIMEOUT_MS),
        move || handle_timeout(generation),
    );
    true
}
