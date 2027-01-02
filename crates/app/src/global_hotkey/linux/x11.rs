use std::sync::{Arc, Mutex, PoisonError, Weak};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, Keycode, Mapping, ModMask, Window};
use x11rb::rust_connection::RustConnection;

use super::{hop, keyboard_remapped, pressed, revoked};
use crate::coordinator::AppCoordinator;
use crate::global_hotkey::page_presses::PAGE_PRESSES;
use crate::global_hotkey::registry::{GlobalShortcut, TimedPresses};
use crate::global_hotkey::search::HotKeyRole;
use crate::global_hotkey::{self, Chord};

const SHIFT: u16 = 1;
const LOCK: u16 = 2;
const CONTROL: u16 = 4;
const ALT: u16 = 8;
const NUM_LOCK: u16 = 16;
const SUPER: u16 = 64;
const LOCK_STATES: [u16; 4] = [0, LOCK, NUM_LOCK, LOCK | NUM_LOCK];
const CHORD_MASK: u16 = SHIFT | CONTROL | ALT | SUPER;
const CORE_GROUP_COLUMNS: usize = 4;
const ALL_MASTER_DEVICES: xinput::DeviceId = 1;
const KEYPAD_KEYSYMS: std::ops::RangeInclusive<u32> = 0xFF80..=0xFFBD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grab {
    ticket: u64,
    role: HotKeyRole,
    keycode: Keycode,
    mods: u16,
    waits_for_release: bool,
}

#[derive(Default)]
struct HeldKeys {
    presses: TimedPresses,
    tickets: [u64; 2],
}

impl HeldKeys {
    fn follow(&mut self, grab: Grab) {
        if std::mem::replace(&mut self.tickets[grab.role.index()], grab.ticket) != grab.ticket {
            self.presses.forget(grab.role);
        }
    }

    fn pressed(&mut self, grab: Grab, at: u32) -> bool {
        self.follow(grab);
        self.presses.pressed(grab.role, u64::from(at))
    }

    fn released(&mut self, grab: Grab, at: u32) {
        self.follow(grab);
        self.presses.released(grab.role, u64::from(at));
    }
}

pub struct X11 {
    connection: Arc<RustConnection>,
    root: Window,
    grabs: Arc<Mutex<Vec<Grab>>>,
    next: u64,
}

pub fn x_modifiers(modifiers: u32) -> u16 {
    let has = |bit: u32| modifiers & bit != 0;
    (if has(global_hotkey::MOD_COMMAND) {
        CONTROL
    } else {
        0
    }) | if has(global_hotkey::MOD_OPTION) {
        ALT
    } else {
        0
    } | if has(global_hotkey::MOD_CONTROL) {
        SUPER
    } else {
        0
    } | if has(global_hotkey::MOD_SHIFT) {
        SHIFT
    } else {
        0
    }
}

fn same_symbol(mapped: u32, wanted: u32) -> bool {
    if mapped == wanted {
        return true;
    }
    let typed = |sym: u32| xkeysym::Keysym::new(sym).key_char();
    mapped != 0
        && !KEYPAD_KEYSYMS.contains(&mapped)
        && typed(wanted).is_some()
        && typed(mapped) == typed(wanted)
}

pub fn find_keycode(
    keysyms: &[u32],
    per_keycode: usize,
    first: Keycode,
    wanted: u32,
) -> Option<(Keycode, bool)> {
    let rows = || keysyms.chunks(per_keycode.max(1)).enumerate();
    let at_level = |level: usize| {
        rows().find_map(|(row, syms)| {
            syms.iter()
                .take(CORE_GROUP_COLUMNS)
                .skip(level)
                .step_by(2)
                .any(|sym| same_symbol(*sym, wanted))
                .then_some(row)
        })
    };
    let (row, shifted) = match at_level(0) {
        Some(row) => (row, false),
        None => (at_level(1)?, true),
    };
    Some((first.checked_add(u8::try_from(row).ok()?)?, shifted))
}

pub fn keyboard_mapping_changed(event: &Event) -> bool {
    matches!(event, Event::MappingNotify(notify) if notify.request == Mapping::KEYBOARD)
}

fn physically_taken(grabs: &[Grab], keycode: Keycode, mods: u16) -> bool {
    grabs
        .iter()
        .any(|grab| grab.keycode == keycode && grab.mods == mods)
}

fn grabbed(grabs: &Mutex<Vec<Grab>>, keycode: Keycode, state: u16) -> Option<Grab> {
    let mods = state & CHORD_MASK;
    grabs
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|grab| !grab.waits_for_release && grab.keycode == keycode && grab.mods == mods)
        .copied()
}

fn grabs_on(grabs: &Mutex<Vec<Grab>>, keycode: Keycode) -> Vec<Grab> {
    let grabs = grabs.lock().unwrap_or_else(PoisonError::into_inner);
    let on_key = grabs.iter().filter(|grab| grab.keycode == keycode);
    on_key.copied().collect()
}

fn ungrab(
    connection: &RustConnection,
    root: Window,
    (keycode, mods): (Keycode, u16),
    locks: &[u16],
) {
    for lock in locks {
        if let Err(problem) = connection.ungrab_key(keycode, root, ModMask::from(mods | lock)) {
            log::debug!("the X server didn't release a global shortcut: {problem}");
        }
    }
    if let Err(problem) = connection.flush() {
        log::debug!("the X connection didn't flush: {problem}");
    }
}

fn take(connection: &RustConnection, root: Window, (keycode, mods): (Keycode, u16)) -> bool {
    for (done, lock) in LOCK_STATES.iter().enumerate() {
        let grabbed = connection
            .grab_key(
                false,
                root,
                ModMask::from(mods | lock),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .ok()
            .and_then(|cookie| cookie.check().ok())
            .is_some();
        if !grabbed {
            ungrab(connection, root, (keycode, mods), &LOCK_STATES[..done]);
            return false;
        }
    }
    true
}

fn note_key_up(role: HotKeyRole) {
    if role == HotKeyRole::Search {
        PAGE_PRESSES.key_is_up();
    }
}

fn is_down(connection: &RustConnection, keycode: Keycode) -> bool {
    let keymap = connection.query_keymap().ok();
    let keymap = keymap.and_then(|cookie| cookie.reply().ok());
    keymap.is_some_and(|map| map.keys[usize::from(keycode / 8)] & (1 << (keycode % 8)) != 0)
}

fn hear_releases(connection: &RustConnection, root: Window, hear: bool) -> bool {
    let mask = if hear {
        xinput::XIEventMask::RAW_KEY_RELEASE
    } else {
        xinput::XIEventMask::default()
    };
    let masks = [xinput::EventMask {
        deviceid: ALL_MASTER_DEVICES,
        mask: vec![mask],
    }];
    let version = connection.xinput_xi_query_version(2, 1).ok();
    version.is_some_and(|cookie| cookie.reply().is_ok())
        && connection
            .xinput_xi_select_events(root, &masks)
            .ok()
            .is_some_and(|cookie| cookie.check().is_ok())
}

enum Handover {
    Taken,
    Refused,
    HeldAgain,
}

fn take_waiting(
    grabs: &mut Vec<Grab>,
    released: u32,
    mut take: impl FnMut(Grab) -> Handover,
) -> Vec<Grab> {
    let mut refused = Vec::new();
    grabs.retain_mut(|grab| {
        if !grab.waits_for_release || u32::from(grab.keycode) != released {
            return true;
        }
        match take(*grab) {
            Handover::Taken => grab.waits_for_release = false,
            Handover::HeldAgain => {}
            Handover::Refused => {
                refused.push(*grab);
                return false;
            }
        }
        true
    });
    refused
}

fn grab_released_keys(
    connection: &RustConnection,
    root: Window,
    grabs: &Mutex<Vec<Grab>>,
    keycode: u32,
) -> Vec<Grab> {
    let mut grabs = grabs.lock().unwrap_or_else(PoisonError::into_inner);
    let refused = take_waiting(&mut grabs, keycode, |grab| {
        note_key_up(grab.role);
        if is_down(connection, grab.keycode) {
            Handover::HeldAgain
        } else if take(connection, root, (grab.keycode, grab.mods)) {
            Handover::Taken
        } else {
            Handover::Refused
        }
    });
    if !grabs.iter().any(|grab| grab.waits_for_release) {
        hear_releases(connection, root, false);
    }
    refused
}

impl X11 {
    pub fn start(coordinator: Weak<AppCoordinator>) -> Option<Self> {
        let (connection, screen) = match x11rb::connect(None) {
            Ok(connected) => connected,
            Err(problem) => {
                log::info!("the X server didn't take a global shortcut connection: {problem}");
                return None;
            }
        };
        let root = connection.setup().roots.get(screen)?.root;
        let connection = Arc::new(connection);
        let grabs = Arc::new(Mutex::new(Vec::new()));
        let listening = (Arc::clone(&connection), Arc::clone(&grabs));
        let started = crate::counted::thread_under(
            "ardia-global-shortcuts",
            crate::counted::token(),
            move || listen(&listening.0, root, &listening.1, &coordinator),
        );
        if let Err(problem) = started {
            log::warn!("the global shortcut thread didn't start: {problem}");
            return None;
        }
        Some(X11 {
            connection,
            root,
            grabs,
            next: 0,
        })
    }

    fn keycode(&self, keysym: u32) -> Option<(Keycode, bool)> {
        let setup = self.connection.setup();
        let first = setup.min_keycode;
        let count = setup.max_keycode.checked_sub(first)?.checked_add(1)?;
        let mapping = self
            .connection
            .get_keyboard_mapping(first, count)
            .ok()?
            .reply()
            .ok()?;
        find_keycode(
            &mapping.keysyms,
            usize::from(mapping.keysyms_per_keycode),
            first,
            keysym,
        )
    }
}

impl GlobalShortcut for X11 {
    type Handle = u64;

    fn commit(&mut self) {}

    fn register(&mut self, role: HotKeyRole, chord: Chord) -> Option<u64> {
        let (keycode, shifted) = self.keycode(chord.key_code)?;
        let mods = x_modifiers(chord.modifiers) | if shifted { SHIFT } else { 0 };
        let mut grabs = self.grabs.lock().unwrap_or_else(PoisonError::into_inner);
        if physically_taken(&grabs, keycode, mods) {
            log::info!("another global shortcut already holds this key");
            return None;
        }
        let waits_for_release = is_down(&self.connection, keycode)
            && hear_releases(&self.connection, self.root, true)
            && is_down(&self.connection, keycode);
        if !waits_for_release {
            note_key_up(role);
            if !take(&self.connection, self.root, (keycode, mods)) {
                return None;
            }
        }
        self.next += 1;
        let ticket = self.next;
        grabs.push(Grab {
            ticket,
            role,
            keycode,
            mods,
            waits_for_release,
        });
        Some(ticket)
    }

    fn unregister(&mut self, _: HotKeyRole, ticket: u64) {
        let released = {
            let mut grabs = self.grabs.lock().unwrap_or_else(PoisonError::into_inner);
            let at = grabs.iter().position(|grab| grab.ticket == ticket);
            at.map(|at| grabs.remove(at))
        };
        if let Some(grab) = released {
            let key = (grab.keycode, grab.mods);
            ungrab(&self.connection, self.root, key, &LOCK_STATES);
        }
    }
}

fn listen(
    connection: &RustConnection,
    root: Window,
    grabs: &Mutex<Vec<Grab>>,
    coordinator: &Weak<AppCoordinator>,
) {
    let mut held = HeldKeys::default();
    while coordinator.strong_count() > 0 {
        let event = match connection.wait_for_event() {
            Ok(event) => event,
            Err(problem) => {
                log::info!("the global shortcut connection to the X server closed: {problem}");
                return;
            }
        };
        match event {
            Event::KeyPress(key) => {
                let Some(grab) = grabbed(grabs, key.detail, u16::from(key.state)) else {
                    continue;
                };
                if held.pressed(grab, key.time) {
                    let (role, ticket) = (grab.role, grab.ticket);
                    hop(coordinator, move |app| {
                        let closed_the_bar = role == HotKeyRole::Search
                            && gpui_platform::x11_popup_lost_keyboard_since(key.time);
                        if !closed_the_bar {
                            pressed(app, role, ticket, None);
                        }
                    });
                }
            }
            Event::KeyRelease(key) => {
                for grab in grabs_on(grabs, key.detail) {
                    held.released(grab, key.time);
                }
            }
            Event::XinputRawKeyRelease(key) => {
                for grab in grab_released_keys(connection, root, grabs, key.detail) {
                    hop(coordinator, move |app| revoked(app, grab.role, grab.ticket));
                }
            }
            event if keyboard_mapping_changed(&event) => {
                hop(coordinator, keyboard_remapped);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ALT, CONTROL, Grab, Handover, HeldKeys, LOCK, NUM_LOCK, SHIFT, SUPER, find_keycode,
        grabbed, grabs_on, keyboard_mapping_changed, physically_taken, take_waiting, x_modifiers,
    };
    use crate::global_hotkey::search::HotKeyRole;
    use crate::global_hotkey::{MOD_COMMAND, MOD_CONTROL, MOD_OPTION, MOD_SHIFT};
    use std::sync::Mutex;

    #[test]
    fn chord_modifiers_map_to_the_x_masks() {
        assert_eq!(x_modifiers(MOD_COMMAND | MOD_OPTION), CONTROL | ALT);
        assert_eq!(x_modifiers(MOD_CONTROL | MOD_SHIFT), SUPER | SHIFT);
        assert_eq!(x_modifiers(0), 0);
    }

    const US_SLASH_AND_N: [u32; 8] = [0x2F, 0x3F, 0x2F, 0x3F, 0x6E, 0x4E, 0x6E, 0x4E];

    #[test]
    fn a_symbol_on_the_shift_level_grabs_with_shift() {
        assert_eq!(
            find_keycode(&US_SLASH_AND_N, 4, 61, 0x3F),
            Some((61, true)),
            "Ctrl+? grabs Shift+slash, not plain slash"
        );
        assert_eq!(
            find_keycode(&US_SLASH_AND_N, 4, 61, 0x2F),
            Some((61, false))
        );
        assert_eq!(
            find_keycode(&US_SLASH_AND_N, 4, 61, 0x6E),
            Some((62, false))
        );
        assert_eq!(find_keycode(&US_SLASH_AND_N, 4, 61, 0x5A), None);
    }

    #[test]
    fn a_legacy_cyrillic_keymap_matches_by_character() {
        let cyrillic_de = [0x64, 0x44, 0x06C4, 0x06E4];
        assert_eq!(find_keycode(&cyrillic_de, 2, 40, 0x06C4), Some((41, false)));
        assert_eq!(
            find_keycode(&cyrillic_de, 2, 40, 0x0100_0434),
            Some((41, false)),
            "a Unicode keysym still finds the legacy Cyrillic_de key"
        );
        assert_eq!(
            find_keycode(&[0x0100_0434, 0], 2, 40, 0x06C4),
            Some((40, false))
        );
    }

    #[test]
    fn a_symbol_in_a_secondary_layout_group_is_found() {
        let us_then_russian = [0x64, 0x44, 0x06C4, 0x06E4, 0, 0, 0, 0];
        assert_eq!(
            find_keycode(&us_then_russian, 8, 40, 0x06C4),
            Some((40, false)),
            "Cyrillic_de sits in the second group of the d key"
        );
        assert_eq!(
            find_keycode(&us_then_russian, 8, 40, 0x06E4),
            Some((40, true))
        );
        assert_eq!(
            find_keycode(&us_then_russian, 8, 40, 0x64),
            Some((40, false))
        );
    }

    #[test]
    fn a_symbol_that_needs_alt_gr_is_never_grabbed_as_the_plain_key() {
        let euro_on_e = [0x65, 0x45, 0x65, 0x45, 0x20AC, 0x20AC, 0, 0];
        assert_eq!(
            find_keycode(&euro_on_e, 8, 26, 0x20AC),
            None,
            "Ctrl+\u{20ac} must not register as Ctrl+E"
        );
        assert_eq!(find_keycode(&euro_on_e, 8, 26, 0x65), Some((26, false)));
    }

    #[test]
    fn a_main_keyboard_symbol_is_never_grabbed_on_the_keypad() {
        let equal_plus_and_keypad = [
            0x3D, 0x2B, 0x3D, 0x2B, 0x38, 0x2A, 0x38, 0x2A, 0xFFAB, 0xFFAB, 0xFFAB, 0xFFAB, 0xFFAA,
            0xFFAA, 0xFFAA, 0xFFAA,
        ];
        assert_eq!(
            find_keycode(&equal_plus_and_keypad, 4, 21, 0x2B),
            Some((21, true)),
            "Ctrl++ grabs Shift+equal, not KP_Add"
        );
        assert_eq!(
            find_keycode(&equal_plus_and_keypad, 4, 21, 0x2A),
            Some((22, true)),
            "Ctrl+* grabs Shift+8, not KP_Multiply"
        );
        assert_eq!(
            find_keycode(&equal_plus_and_keypad, 4, 21, 0xFFAB),
            Some((23, false))
        );
        assert_eq!(find_keycode(&[0xFFAB, 0xFFAB], 2, 86, 0x2B), None);
    }

    #[test]
    fn two_roles_never_share_one_physical_grab() {
        let little = Grab {
            ticket: 1,
            role: HotKeyRole::Little,
            keycode: 61,
            mods: CONTROL | SHIFT,
            waits_for_release: false,
        };
        assert!(
            physically_taken(&[little], 61, CONTROL | SHIFT),
            "Ctrl+? and Ctrl+Shift+/ are the same key on a US keyboard"
        );
        assert!(!physically_taken(&[little], 61, CONTROL));
        assert!(!physically_taken(&[], 61, CONTROL | SHIFT));
    }

    #[test]
    fn a_keyboard_mapping_change_is_noticed() {
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::{Mapping, MappingNotifyEvent};
        let notify = |request| {
            Event::MappingNotify(MappingNotifyEvent {
                response_type: 34,
                sequence: 0,
                request,
                first_keycode: 8,
                count: 248,
            })
        };
        assert!(keyboard_mapping_changed(&notify(Mapping::KEYBOARD)));
        assert!(!keyboard_mapping_changed(&notify(Mapping::POINTER)));
        assert!(!keyboard_mapping_changed(&notify(Mapping::MODIFIER)));
    }

    #[test]
    fn caps_lock_and_num_lock_still_match_the_grab() {
        let grab = Grab {
            ticket: 3,
            role: HotKeyRole::Little,
            keycode: 57,
            mods: CONTROL | ALT,
            waits_for_release: false,
        };
        let grabs = Mutex::new(vec![grab]);
        assert_eq!(grabbed(&grabs, 57, CONTROL | ALT), Some(grab));
        assert_eq!(
            grabbed(&grabs, 57, CONTROL | ALT | LOCK | NUM_LOCK),
            Some(grab)
        );
        assert_eq!(grabbed(&grabs, 57, CONTROL), None);
        assert_eq!(grabbed(&grabs, 58, CONTROL | ALT), None);
    }

    const K: u8 = 45;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Step {
        Modifiers { down: bool },
        KeyDown,
        KeyUp,
        Repeat,
        ArdiaInFront,
        OtherAppInFront { waits: bool },
    }

    const STEPS: [Step; 8] = [
        Step::Modifiers { down: true },
        Step::Modifiers { down: false },
        Step::KeyDown,
        Step::KeyUp,
        Step::Repeat,
        Step::ArdiaInFront,
        Step::OtherAppInFront { waits: true },
        Step::OtherAppInFront { waits: false },
    ];

    #[derive(Default)]
    struct Desk {
        now: u32,
        modifiers: bool,
        key: bool,
        next: u64,
        grabs: Mutex<Vec<Grab>>,
        grab_runs: bool,
        held: HeldKeys,
        fired: usize,
    }

    impl Desk {
        fn grab_starts(&self) -> bool {
            self.modifiers
                && grabs_on(&self.grabs, K)
                    .iter()
                    .any(|g| !g.waits_for_release)
        }

        fn hears_press(&mut self) {
            let state = if self.modifiers { CONTROL | ALT } else { 0 };
            if let Some(grab) = grabbed(&self.grabs, K, state) {
                self.fired += usize::from(self.held.pressed(grab, self.now));
            }
        }

        fn hears_release(&mut self) {
            for grab in grabs_on(&self.grabs, K) {
                self.held.released(grab, self.now);
            }
        }

        fn step(&mut self, step: Step) -> bool {
            self.now += 1;
            let fired = self.fired;
            let mut runs = 0;
            match step {
                Step::Modifiers { down } if down != self.modifiers => self.modifiers = down,
                Step::KeyDown if !self.key => {
                    self.key = true;
                    self.grab_runs = self.grab_starts();
                    if self.grab_runs {
                        self.hears_press();
                    }
                    let other_app_in_front = !self.grabs.lock().unwrap().is_empty();
                    runs = usize::from(self.modifiers && other_app_in_front);
                }
                Step::KeyUp if self.key => {
                    self.key = false;
                    if std::mem::take(&mut self.grab_runs) {
                        self.hears_release();
                    }
                    let refused =
                        take_waiting(&mut self.grabs.lock().unwrap(), u32::from(K), |_| {
                            Handover::Taken
                        });
                    assert!(refused.is_empty());
                }
                Step::Repeat if self.key => {
                    self.grab_runs |= self.grab_starts();
                    if self.grab_runs {
                        self.hears_release();
                        self.hears_press();
                    }
                }
                Step::ArdiaInFront => self.grabs.lock().unwrap().clear(),
                Step::OtherAppInFront { waits } if self.grabs.lock().unwrap().is_empty() => {
                    self.next += 1;
                    self.grabs.lock().unwrap().push(Grab {
                        ticket: self.next,
                        role: HotKeyRole::Search,
                        keycode: K,
                        mods: CONTROL | ALT,
                        waits_for_release: waits && self.key,
                    });
                }
                _ => return false,
            }
            assert_eq!(self.fired - fired, runs, "{step:?}");
            true
        }
    }

    #[test]
    fn a_shortcut_runs_on_every_press_and_on_no_repeat_in_any_order_of_events() {
        const DEPTH: u32 = 7;
        let mut presses = 0;
        for order in 0..STEPS.len().pow(DEPTH) {
            let mut desk = Desk::default();
            let steps = (0..DEPTH).map(|at| STEPS[order / STEPS.len().pow(at) % STEPS.len()]);
            for step in steps {
                if !desk.step(step) {
                    break;
                }
            }
            presses += desk.fired;
        }
        assert!(presses > 0);
    }

    #[test]
    fn only_the_released_key_is_grabbed_and_only_while_it_stays_up() {
        let grab = |ticket, keycode, waits_for_release| Grab {
            ticket,
            role: HotKeyRole::Search,
            keycode,
            mods: CONTROL,
            waits_for_release,
        };
        let others = [grab(2, 44, true), grab(3, K, false)];
        for (handover, left, refused) in [
            (Handover::Taken, Some(grab(1, K, false)), 0),
            (Handover::HeldAgain, Some(grab(1, K, true)), 0),
            (Handover::Refused, None, 1),
        ] {
            let mut grabs = vec![grab(1, K, true), others[0], others[1]];
            let mut handover = Some(handover);
            let dropped = take_waiting(&mut grabs, u32::from(K), |asked| {
                assert_eq!(asked.ticket, 1);
                handover.take().expect("asked once")
            });
            assert_eq!(dropped.len(), refused);
            let expected: Vec<Grab> = left.into_iter().chain(others).collect();
            assert_eq!(grabs, expected);
        }
    }

    #[test]
    fn a_keyboard_remap_between_a_repeats_release_and_press_runs_nothing() {
        let mut desk = Desk::default();
        for step in [
            Step::OtherAppInFront { waits: true },
            Step::Modifiers { down: true },
            Step::KeyDown,
        ] {
            assert!(desk.step(step));
        }
        assert_eq!(desk.fired, 1);
        desk.hears_release();
        assert!(desk.step(Step::ArdiaInFront));
        assert!(desk.step(Step::OtherAppInFront { waits: true }));
        desk.hears_press();
        assert_eq!(desk.fired, 1);
        for step in [Step::Repeat, Step::KeyUp, Step::KeyDown] {
            assert!(desk.step(step));
        }
        assert_eq!(desk.fired, 2);
    }
}
