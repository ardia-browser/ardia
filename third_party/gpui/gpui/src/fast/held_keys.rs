use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::{App, DispatchEventResult, PlatformInput, Window, WindowId};

const MOST_KEYS: usize = 16;
const LATEST_QUEUED_REPEAT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
enum Repeating {
    No,
    Yes,
    LetGo(Instant),
}

impl Repeating {
    fn at(self, now: Instant) -> bool {
        match self {
            Repeating::No => false,
            Repeating::Yes => true,
            Repeating::LetGo(at) => now.saturating_duration_since(at) < LATEST_QUEUED_REPEAT,
        }
    }
}

#[derive(Default)]
struct NativePress {
    is_a_repeat: bool,
    any_shift_names: Vec<String>,
}

thread_local! {
    static NATIVE_PRESS: RefCell<Option<NativePress>> = const { RefCell::new(None) };
    static KEY_REPEATS: Cell<Repeating> = const { Cell::new(Repeating::No) };
    static HELD_SINCE_A_WINDOW_CLOSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[doc(hidden)]
pub fn note_key_repeats(repeats: bool) {
    KEY_REPEATS.set(if repeats {
        Repeating::Yes
    } else {
        Repeating::No
    });
}

#[doc(hidden)]
pub fn note_key_let_go() {
    if matches!(KEY_REPEATS.get(), Repeating::Yes) {
        KEY_REPEATS.set(Repeating::LetGo(Instant::now()));
    }
}

#[doc(hidden)]
pub fn key_repeats() -> bool {
    KEY_REPEATS.get().at(Instant::now())
}

#[doc(hidden)]
pub fn dispatch_native_key<R>(
    is_a_repeat: bool,
    any_shift_names: Vec<String>,
    dispatch: impl FnOnce() -> R,
) -> R {
    struct Ended;
    impl Drop for Ended {
        fn drop(&mut self) {
            NATIVE_PRESS.take();
        }
    }
    let _ended = Ended;
    NATIVE_PRESS.set(Some(NativePress {
        is_a_repeat,
        any_shift_names,
    }));
    dispatch()
}

#[doc(hidden)]
pub fn note_keys_held_since_a_window_closed(names: Vec<String>) {
    HELD_SINCE_A_WINDOW_CLOSED.set(names);
}

#[doc(hidden)]
pub fn key_held_since_a_window_closed(names: &[String]) -> bool {
    HELD_SINCE_A_WINDOW_CLOSED.with_borrow(|held| names.iter().any(|name| held.contains(name)))
}

#[derive(Clone, Copy)]
enum Press {
    New,
    Repeat,
    InPage {
        marked_repeat: bool,
        held_since_a_window_closed: bool,
    },
}

struct HeldKey {
    names: Vec<String>,
    pressed_in: WindowId,
}

#[derive(Default)]
pub(crate) struct HeldKeys(VecDeque<HeldKey>);

impl HeldKeys {
    fn outlived_its_window(
        &mut self,
        window: WindowId,
        names: &[String],
        press: Press,
        is_open: impl Fn(WindowId) -> bool,
    ) -> bool {
        let is_this = |key: &HeldKey| names.iter().any(|name| key.names.contains(name));
        let known = self.0.iter().find(|key| is_this(key));
        let closed = known.is_some_and(|key| !is_open(key.pressed_in));
        let held = match press {
            Press::New => false,
            Press::Repeat => true,
            Press::InPage {
                held_since_a_window_closed,
                ..
            } if closed => held_since_a_window_closed,
            Press::InPage { marked_repeat, .. } => known.is_some() && marked_repeat,
        };
        if held && known.is_some() {
            return closed;
        }
        self.0.retain(|key| !is_this(key));
        if self.0.len() == MOST_KEYS {
            self.0.pop_front();
        }
        self.0.push_back(HeldKey {
            names: names.to_vec(),
            pressed_in: window,
        });
        false
    }

    fn let_go(&mut self, name: &String, is_open: impl Fn(WindowId) -> bool) {
        self.0
            .retain(|key| !key.names.contains(name) || !is_open(key.pressed_in));
    }
}

pub(crate) fn drop_outlived(
    window: &Window,
    event: &PlatformInput,
    cx: &mut App,
) -> Option<DispatchEventResult> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let press = match event {
        PlatformInput::KeyDown(press) => press,
        PlatformInput::KeyUp(release) => {
            note_key_let_go();
            let windows = &cx.windows;
            cx.held_keys.let_go(&release.keystroke.key, |origin| {
                windows.contains_key(origin)
            });
            return None;
        }
        PlatformInput::MouseDown(_) => {
            note_key_repeats(false);
            return None;
        }
        _ => return None,
    };
    let native = NATIVE_PRESS.take().unwrap_or_default();
    let mut names = native.any_shift_names;
    names.push(press.keystroke.key.clone());
    note_key_repeats(press.is_held || native.is_a_repeat);
    let kind = if press.is_held || native.is_a_repeat {
        Press::Repeat
    } else {
        Press::New
    };
    let windows = &cx.windows;
    cx.held_keys
        .outlived_its_window(window.window_handle().window_id(), &names, kind, |origin| {
            windows.contains_key(origin)
        })
        .then_some(DispatchEventResult {
            propagate: false,
            default_prevented: true,
            invalidated: false,
        })
}

impl App {
    #[doc(hidden)]
    pub fn page_key_outlived_its_window(
        &mut self,
        window: WindowId,
        names: &[String],
        marked_repeat: bool,
        held_since_a_window_closed: bool,
    ) -> bool {
        note_key_repeats(marked_repeat || held_since_a_window_closed);
        let windows = &self.windows;
        self.held_keys.outlived_its_window(
            window,
            names,
            Press::InPage {
                marked_repeat,
                held_since_a_window_closed,
            },
            |origin| windows.contains_key(origin),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, LATEST_QUEUED_REPEAT, Repeating};

    #[test]
    fn a_repeat_still_queued_when_its_key_is_let_go_stays_a_repeat() {
        let let_go = Instant::now();
        let after = |wait| Repeating::LetGo(let_go).at(let_go + wait);
        assert!(after(Duration::ZERO) && after(LATEST_QUEUED_REPEAT / 2));
        assert!(!after(LATEST_QUEUED_REPEAT));
        assert!(Repeating::Yes.at(let_go) && !Repeating::No.at(let_go));
    }
}
