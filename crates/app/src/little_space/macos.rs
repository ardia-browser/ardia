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
    SPACE_SWITCH_RETRY_MS, SPACE_SWITCH_TIMEOUT_MS, SpaceSwitchMachine, SwitchEvent, SwitchOutcome,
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
        host.windows.clear();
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

fn order_survivors(winner: Option<&AnyObject>, survivors: &[Retained<AnyObject>]) {
    let winner_number = winner.map(|window| unsafe { msg_send![window, windowNumber] });
    if winner_number.is_some_and(|number: isize| number <= 0) {
        return;
    }
    for window in survivors {
        let object = &**window;
        let visible: bool = unsafe { msg_send![object, isVisible] };
        if visible || winner.is_some_and(|winner| std::ptr::eq(winner, object)) {
            continue;
        }
        let handle = NativeWindowHandle(std::ptr::from_ref(object).cast_mut().cast());
        let behavior = if winner.is_some() {
            SpaceBehavior::AuxiliaryOnly
        } else {
            SpaceBehavior::StayOnDesktop
        };
        acted_full_screen::join_full_screen_spaces(handle, behavior);
        unsafe {
            if let Some(number) = winner_number {
                let _: () = msg_send![object, orderWindow: -1isize, relativeTo: number];
            } else {
                let _: () = msg_send![object, orderBack: std::ptr::null_mut::<AnyObject>()];
            }
        }
    }
}

fn finish_switch(winner: Option<&AnyObject>, survivors: &[Retained<AnyObject>]) {
    clear_observers(take_observers_and_prune());
    if let Some(winner) = winner {
        focus_little(winner);
    }
    order_survivors(winner, survivors);
}

fn resolve_outcome(outcome: SwitchOutcome<usize>) {
    match outcome {
        SwitchOutcome::Ignore => {}
        SwitchOutcome::Cancel { survivors } => finish_switch(None, &load_windows(survivors)),
        SwitchOutcome::Complete { winner, deferred } => {
            finish_switch(load_window(winner).as_deref(), &load_windows(deferred));
        }
        SwitchOutcome::Retry {
            destination,
            generation,
        } => {
            let Some(dest) = load_window(destination) else {
                handle_window_closed(destination);
                return;
            };
            if start_space_switch(&dest) && unsafe { msg_send![&*dest, isOnActiveSpace] } {
                advance_switch(generation, false);
                return;
            }
            later_on_main(
                token(),
                Duration::from_millis(SPACE_SWITCH_RETRY_MS),
                move || advance_switch(generation, true),
            );
        }
    }
}

fn handle_window_closed(key: usize) {
    let outcome = with(|host| {
        if host.windows.remove(&key).is_some() {
            host.machine.on_window_closed(key)
        } else {
            SwitchOutcome::Ignore
        }
    });
    if let Some(outcome) = outcome {
        resolve_outcome(outcome);
    }
}

fn handle_user_departed(generation: u64) {
    if let Some(outcome) = with(|host| host.machine.on_user_departed(generation)) {
        resolve_outcome(outcome);
    }
}

fn handle_window_became_key(generation: u64, key: usize) {
    if let Some(outcome) = with(|host| host.machine.on_window_became_key(generation, key)) {
        resolve_outcome(outcome);
    }
}

fn advance_switch(generation: u64, timed_out: bool) {
    let Some(key) = with(|host| host.machine.destination(generation)).flatten() else {
        return;
    };
    let Some(destination) = load_window(key) else {
        handle_window_closed(key);
        return;
    };
    let on_active = unsafe { msg_send![&*destination, isOnActiveSpace] };
    let event = if timed_out {
        SwitchEvent::Timeout {
            app_active: app_active(),
        }
    } else {
        SwitchEvent::SpaceChanged
    };
    if let Some(outcome) = with(|host| host.machine.advance(generation, on_active, event)) {
        resolve_outcome(outcome);
    }
}

fn install_observers(generation: u64) {
    let mut tokens = Vec::new();
    let mut observe = |which, name, object, queue, block| {
        if let Some(center) = note_center::center(which)
            && let Some(token) = note_center::observe_on(&center, name, object, queue, block)
        {
            tokens.push((which, token));
        }
    };
    let close = RcBlock::new(move |note: NonNull<AnyObject>| {
        let window: *mut AnyObject = unsafe { msg_send![note.as_ref(), object] };
        handle_window_closed(window as usize);
    });
    let become_key = RcBlock::new(move |note: NonNull<AnyObject>| {
        let window: *mut AnyObject = unsafe { msg_send![note.as_ref(), object] };
        if !window.is_null() {
            handle_window_became_key(generation, window as usize);
        }
    });
    let resign = RcBlock::new(move |_| handle_user_departed(generation));
    let current_app: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(NSRunningApplication), currentApplication] };
    let activated = RcBlock::new(move |note: NonNull<AnyObject>| {
        let user_info: *mut AnyObject = unsafe { msg_send![note.as_ref(), userInfo] };
        if !user_info.is_null() {
            let key = NSString::from_str("NSWorkspaceApplicationKey");
            let other: *mut AnyObject = unsafe { msg_send![user_info, objectForKey: &*key] };
            if !other.is_null()
                && !current_app
                    .as_ref()
                    .is_some_and(|current| unsafe { msg_send![other, isEqual: &**current] })
            {
                handle_user_departed(generation);
            }
        }
    });
    let space = RcBlock::new(move |_| advance_switch(generation, false));
    observe(
        Center::App,
        "NSWindowWillCloseNotification",
        None,
        Queue::Posting,
        &*close,
    );
    observe(
        Center::App,
        "NSWindowDidBecomeKeyNotification",
        None,
        Queue::Posting,
        &*become_key,
    );
    observe(
        Center::App,
        "NSApplicationDidResignActiveNotification",
        unsafe { app().as_ref() },
        Queue::Posting,
        &*resign,
    );
    observe(
        Center::Workspace,
        "NSWorkspaceDidActivateApplicationNotification",
        None,
        Queue::Main,
        &*activated,
    );
    observe(
        Center::Workspace,
        "NSWorkspaceActiveSpaceDidChangeNotification",
        None,
        Queue::Main,
        &*space,
    );
    let old = with(|host| std::mem::replace(&mut host.observers, tokens)).unwrap_or_default();
    clear_observers(old);
}

pub fn target_for(
    coordinator: &crate::coordinator::AppCoordinator,
    excluding: &state::WindowId,
) -> crate::little_space::SpaceTarget<state::WindowId> {
    use state::windows::WindowKind;

    if !on_main_thread() {
        return crate::little_space::SpaceTarget::None;
    }
    let state = coordinator.shown_state();
    let app = app();
    let app_hidden = !app.is_null() && unsafe { msg_send![app, isHidden] };
    let mut seen = std::collections::HashSet::new();
    let candidates = state
        .focus_order
        .iter()
        .chain(state.window_order.iter())
        .filter_map(|id| {
            if id == excluding
                || !seen.insert(id)
                || !state
                    .window(id.as_str())
                    .is_some_and(|w| matches!(w.kind, WindowKind::Main | WindowKind::Incognito))
                || !coordinator.steady_browser_window(id)
            {
                return None;
            }
            let raw = coordinator.native_of_window(id)? as *mut std::ffi::c_void;
            if !acted_full_screen::plausible_object(NativeWindowHandle(raw)) {
                return None;
            }
            let window = raw.cast::<AnyObject>();
            Some(crate::little_space::SpaceCandidate {
                handle: id.clone(),
                visible: unsafe { msg_send![window, isVisible] },
                miniaturized: unsafe { msg_send![window, isMiniaturized] },
                on_active_space: unsafe { msg_send![window, isOnActiveSpace] },
            })
        });
    crate::little_space::pick_browser_space_target(app_hidden, candidates)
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

pub(crate) fn switch_to_space(
    little_handle: NativeWindowHandle,
    destination_handle: Option<NativeWindowHandle>,
    deferred: Option<crate::window_present::DeferredSpaceSwitch>,
) -> bool {
    if !on_main_thread() {
        return false;
    }
    let Some(little) = retain_window(little_handle) else {
        return false;
    };
    let little_key = Retained::as_ptr(&little) as usize;
    if let Some(deferred) = deferred {
        use crate::window_present::DeferredSpaceSwitch;
        let expected = match deferred {
            DeferredSpaceSwitch::BeforeLink => None,
            DeferredSpaceSwitch::JoinWinner(handle) => Some(handle.0 as usize),
        };
        let enrolled = with(|host| {
            if !host.machine.defer_into_active(little_key, expected) {
                return false;
            }
            host.windows
                .insert(little_key, Weak::from_retained(&little));
            true
        })
        .unwrap_or(false);
        if enrolled {
            acted_full_screen::join_full_screen_spaces(little_handle, SpaceBehavior::AuxiliaryOnly);
        }
        if enrolled || expected.is_some() {
            return enrolled;
        }
    }
    acted_full_screen::join_full_screen_spaces(little_handle, SpaceBehavior::AuxiliaryOnly);
    let destination = destination_handle
        .filter(|dest| dest.0 != little_handle.0)
        .and_then(retain_window);
    let needs_switch = destination.is_some();
    let Some(destination) = destination.filter(|window| start_space_switch(window)) else {
        let survivors = with(|host| host.machine.finish_without_destination(little_key))
            .map(load_windows)
            .unwrap_or_default();
        if !needs_switch || app_active() {
            unhide_if_needed();
            finish_switch(Some(&little), &survivors);
        } else {
            finish_switch(None, std::slice::from_ref(&little));
            order_survivors(None, &survivors);
        }
        return true;
    };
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
        advance_switch(generation, false);
        return true;
    }
    install_observers(generation);
    later_on_main(
        token(),
        Duration::from_millis(SPACE_SWITCH_TIMEOUT_MS),
        move || advance_switch(generation, true),
    );
    true
}
