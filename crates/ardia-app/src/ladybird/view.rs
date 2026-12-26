#![cfg(target_os = "macos")]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;

use ardia_engine::{NativeViewHandle, Rgba};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventPhase, NSResponder, NSView};
use objc2_core_graphics::CGColor;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::hub::HubSession;
use super::protocol::{KeyEventPayload, MouseEventPayload};

const MOUSE_DOWN: u8 = 0;
const MOUSE_UP: u8 = 1;
const MOUSE_MOVE: u8 = 2;
const MOUSE_LEAVE: u8 = 3;
const MOUSE_WHEEL: u8 = 5;

const BTN_NONE: u8 = 0;
const BTN_PRIMARY: u8 = 1;
const BTN_SECONDARY: u8 = 2;
const BTN_MIDDLE: u8 = 4;

const MOD_ALT: u32 = 0x01;
const MOD_CTRL: u32 = 0x02;
const MOD_SHIFT: u32 = 0x04;
const MOD_SUPER: u32 = 0x08;
const MOD_KEYPAD: u32 = 0x10;

const WHEEL_DISCRETE: u8 = 0;
const WHEEL_PRECISE: u8 = 1;

const PHASE_NONE: u8 = 0;
const PHASE_ONGOING: u8 = 1;
const PHASE_MOMENTUM: u8 = 2;
const PHASE_ENDED: u8 = 3;

const KEY_DOWN: u8 = 0;
const KEY_UP: u8 = 1;

pub struct ViewIvars {
    hub: RefCell<Option<Arc<HubSession>>>,
    view_id: Cell<u64>,
    remote_layer: RefCell<Option<Retained<AnyObject>>>,
    remote_context_id: Cell<u32>,
    last_viewport: Cell<(i32, i32, u64)>,
    pinch_active: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ArdiaLadybirdView"]
    #[ivars = ViewIvars]
    pub struct ArdiaLadybirdView;

    unsafe impl NSObjectProtocol for ArdiaLadybirdView {}

    impl ArdiaLadybirdView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> Bool {
            Bool::YES
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> Bool {
            Bool::NO
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> Bool {
            let ok: Bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if ok.as_bool() {
                self.with_hub(|hub, id| hub.set_focus(id, true));
            }
            ok
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> Bool {
            let ok: Bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if ok.as_bool() {
                self.with_hub(|hub, id| hub.set_focus(id, false));
            }
            ok
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, new_size: NSSize) {
            unsafe {
                let _: () = msg_send![super(self), setFrameSize: new_size];
            }
            self.sync_layer_geometry();
            self.push_viewport();
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidMoveToWindow];
            }
            self.sync_layer_geometry();
            self.push_viewport();
            let visible = self.window().is_some() && !self.isHidden();
            self.with_hub(|hub, id| hub.set_visibility(id, visible));
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn view_did_change_backing_properties(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidChangeBackingProperties];
            }
            self.sync_layer_geometry();
            self.push_viewport();
        }

        #[unsafe(method(viewDidHide))]
        fn view_did_hide(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidHide];
            }
            self.with_hub(|hub, id| hub.set_visibility(id, false));
        }

        #[unsafe(method(viewDidUnhide))]
        fn view_did_unhide(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidUnhide];
            }
            self.with_hub(|hub, id| hub.set_visibility(id, true));
            self.push_viewport();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                let _ = window.makeFirstResponder(Some(self));
            }
            self.forward_mouse(event, MOUSE_DOWN, BTN_PRIMARY);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_UP, BTN_PRIMARY);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                let _ = window.makeFirstResponder(Some(self));
            }
            self.forward_mouse(event, MOUSE_DOWN, BTN_SECONDARY);
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_UP, BTN_SECONDARY);
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_DOWN, BTN_MIDDLE);
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_UP, BTN_MIDDLE);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_MOVE, BTN_NONE);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_MOVE, BTN_NONE);
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_MOVE, BTN_NONE);
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_MOVE, BTN_NONE);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &NSEvent) {
            self.forward_mouse(event, MOUSE_LEAVE, BTN_NONE);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let dpr = self.backing_scale();
            let (x, y, sx, sy) = self.event_coords(event, dpr);
            let precise = event.hasPreciseScrollingDeltas();
            let raw_dx = event.scrollingDeltaX();
            let raw_dy = event.scrollingDeltaY();
            let (dx, dy) = if precise {
                (-raw_dx * dpr, -raw_dy * dpr)
            } else {
                (-raw_dx * 40.0 * dpr, -raw_dy * 40.0 * dpr)
            };
            let precision = if precise {
                WHEEL_PRECISE
            } else {
                WHEEL_DISCRETE
            };
            let tick_factor = if precise { 3.0 } else { 1.0 };
            let phase = scroll_phase(event);
            let payload = MouseEventPayload {
                kind: MOUSE_WHEEL,
                x,
                y,
                screen_x: sx,
                screen_y: sy,
                button: BTN_NONE,
                buttons: current_mouse_buttons(),
                modifiers: modifiers_of(event),
                wheel_delta_x: dx,
                wheel_delta_y: dy,
                wheel_tick_120ths_x: dx * tick_factor,
                wheel_tick_120ths_y: dy * tick_factor,
                wheel_precision: precision,
                scroll_phase: phase,
                click_count: 0,
            };
            self.with_hub(|hub, id| hub.send_mouse_event(id, payload));
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify_with_event(&self, event: &NSEvent) {
            let dpr = self.backing_scale();
            let (x, y, _, _) = self.event_coords(event, dpr);
            let phase = event.phase();
            let continues = self.ivars().pinch_active.get() && phase != NSEventPhase::Began;
            let ended = matches!(phase, NSEventPhase::Ended | NSEventPhase::Cancelled);
            self.ivars().pinch_active.set(!ended);
            let scale_delta = event.magnification();
            let modifiers = modifiers_of(event);
            self.with_hub(|hub, id| {
                hub.send_pinch_event(id, x, y, modifiers, scale_delta, continues);
            });
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let mods = modifiers_of(event);
            if mods & MOD_SUPER != 0 {
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
                return;
            }
            self.forward_key(event, KEY_DOWN);
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, event: &NSEvent) {
            self.forward_key(event, KEY_UP);
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            let _: &NSEvent = event;
            Bool::NO
        }
    }
);

impl ArdiaLadybirdView {
    pub fn new(
        mtm: MainThreadMarker,
        hub: Arc<HubSession>,
        view_id: u64,
        backdrop: Option<Rgba>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ViewIvars {
            hub: RefCell::new(Some(hub)),
            view_id: Cell::new(view_id),
            remote_layer: RefCell::new(None),
            remote_context_id: Cell::new(0),
            last_viewport: Cell::new((0, 0, 0)),
            pinch_active: Cell::new(false),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setWantsLayer(true);
        if let Some(color) = backdrop {
            view.set_backdrop_color(color);
        }
        view.ensure_remote_layer_host();
        view.sync_layer_geometry();
        view
    }

    pub fn handle(&self) -> NativeViewHandle {
        NativeViewHandle((self as *const Self).cast_mut().cast::<c_void>())
    }

    pub fn set_remote_context_id(&self, context_id: u32) {
        self.ivars().remote_context_id.set(context_id);
        self.ensure_remote_layer_host();
        if let Some(host) = self.ivars().remote_layer.borrow().as_ref() {
            unsafe {
                let _: () = msg_send![&**host, setContextId: context_id];
            }
        }
        self.sync_layer_geometry();
    }

    pub fn remote_context_id(&self) -> u32 {
        self.ivars().remote_context_id.get()
    }

    pub fn set_backdrop_color(&self, color: Rgba) {
        let layer: Option<Retained<AnyObject>> = unsafe { msg_send![self, layer] };
        let Some(layer) = layer else {
            return;
        };
        let cg = CGColor::new_srgb(color.r, color.g, color.b, color.a);
        unsafe {
            let raw: *const CGColor = &*cg;
            let _: () = msg_send![&*layer, setBackgroundColor: raw];
        }
    }

    pub fn detach_hub(&self) {
        self.ivars().hub.borrow_mut().take();
        self.ivars().view_id.set(0);
    }

    pub fn push_viewport(&self) {
        let bounds = self.bounds();
        let dpr = self.backing_scale();
        let width = (bounds.size.width * dpr).round().max(1.0) as i32;
        let height = (bounds.size.height * dpr).round().max(1.0) as i32;
        let key = (width, height, dpr.to_bits());
        if self.ivars().last_viewport.get() == key {
            return;
        }
        self.ivars().last_viewport.set(key);
        self.with_hub(|hub, id| hub.set_viewport(id, width, height, dpr));
    }

    fn with_hub(&self, run: impl FnOnce(&Arc<HubSession>, u64)) {
        let view_id = self.ivars().view_id.get();
        if view_id == 0 {
            return;
        }
        if let Some(hub) = self.ivars().hub.borrow().as_ref() {
            run(hub, view_id);
        }
    }

    fn ensure_remote_layer_host(&self) {
        if self.ivars().remote_layer.borrow().is_some() {
            return;
        }
        let Some(host_class) = layer_host_class() else {
            return;
        };
        let layer: Option<Retained<AnyObject>> = unsafe { msg_send![self, layer] };
        let Some(root_layer) = layer else {
            return;
        };
        let host: Option<Retained<AnyObject>> = unsafe { msg_send![host_class, layer] };
        let Some(host) = host else {
            return;
        };
        unsafe {
            let _: () = msg_send![&*root_layer, setMasksToBounds: Bool::YES];
            let _: () = msg_send![&*host, setGeometryFlipped: Bool::NO];
            let _: () = msg_send![&*host, setAutoresizingMask: 18u32];
            let _: () = msg_send![&*root_layer, addSublayer: &*host];
        }
        let existing = self.ivars().remote_context_id.get();
        if existing != 0 {
            unsafe {
                let _: () = msg_send![&*host, setContextId: existing];
            }
        }
        *self.ivars().remote_layer.borrow_mut() = Some(host);
    }

    fn sync_layer_geometry(&self) {
        let layer: Option<Retained<AnyObject>> = unsafe { msg_send![self, layer] };
        let Some(root_layer) = layer else {
            return;
        };
        if let Some(host) = self.ivars().remote_layer.borrow().as_ref() {
            let bounds: NSRect = unsafe { msg_send![&*root_layer, bounds] };
            let scale = self.backing_scale();
            unsafe {
                let _: () = msg_send![&**host, setFrame: bounds];
                let _: () = msg_send![&**host, setContentsScale: scale];
            }
        }
    }

    fn backing_scale(&self) -> f64 {
        self.window()
            .map(|w| w.backingScaleFactor())
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(2.0)
    }

    fn event_coords(&self, event: &NSEvent, dpr: f64) -> (i32, i32, i32, i32) {
        let in_window = event.locationInWindow();
        let local = self.convertPoint_fromView(in_window, None);
        let bounds = self.bounds();
        let x = (local.x * dpr).round() as i32;
        let y = ((bounds.size.height - local.y) * dpr).round() as i32;
        let screen = self
            .window()
            .map(|w| w.convertPointToScreen(in_window))
            .unwrap_or(in_window);
        let sx = (screen.x * dpr).round() as i32;
        let sy = (screen.y * dpr).round() as i32;
        (x, y, sx, sy)
    }

    fn forward_mouse(&self, event: &NSEvent, kind: u8, button: u8) {
        let dpr = self.backing_scale();
        let (x, y, sx, sy) = self.event_coords(event, dpr);
        let click_count = if kind == MOUSE_DOWN || kind == MOUSE_UP {
            event.clickCount() as i32
        } else {
            0
        };
        let payload = MouseEventPayload {
            kind,
            x,
            y,
            screen_x: sx,
            screen_y: sy,
            button,
            buttons: current_mouse_buttons(),
            modifiers: modifiers_of(event),
            wheel_delta_x: 0.0,
            wheel_delta_y: 0.0,
            wheel_tick_120ths_x: 0.0,
            wheel_tick_120ths_y: 0.0,
            wheel_precision: WHEEL_DISCRETE,
            scroll_phase: PHASE_NONE,
            click_count,
        };
        self.with_hub(|hub, id| hub.send_mouse_event(id, payload));
    }

    fn forward_key(&self, event: &NSEvent, kind: u8) {
        let chars = event
            .characters()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let unmod = event
            .charactersIgnoringModifiers()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let code_point = chars.chars().next().map_or(0, |c| c as u32);
        let mac_key_code = event.keyCode();
        let key = map_key_code(mac_key_code, unmod.chars().next());
        let repeat = kind == KEY_DOWN && event.isARepeat();
        let modifiers = modifiers_of(event);
        let should_insert_text = kind == KEY_DOWN
            && code_point >= 0x20
            && code_point != 0x7f
            && (modifiers & (MOD_CTRL | MOD_SUPER)) == 0
            && !matches!(code_point, 0xF700..=0xF8FF);
        let payload = KeyEventPayload {
            kind,
            key,
            modifiers,
            code_point: if matches!(code_point, 0xF700..=0xF8FF) {
                0
            } else {
                code_point
            },
            repeat,
            should_insert_text,
        };
        self.with_hub(|hub, id| hub.send_key_event(id, payload));
    }
}

fn layer_host_class() -> Option<&'static AnyClass> {
    let cls = AnyClass::get(c"CALayerHost")?;
    let responds_set = cls.instance_method(sel!(setContextId:)).is_some();
    let responds_get = cls.instance_method(sel!(contextId)).is_some();
    (responds_set && responds_get).then_some(cls)
}

pub fn can_host_remote_layers() -> bool {
    layer_host_class().is_some()
}

fn current_mouse_buttons() -> u8 {
    let mask = NSEvent::pressedMouseButtons();
    let mut buttons = BTN_NONE;
    if mask & 1 != 0 {
        buttons |= BTN_PRIMARY;
    }
    if mask & 2 != 0 {
        buttons |= BTN_SECONDARY;
    }
    if mask & 4 != 0 {
        buttons |= BTN_MIDDLE;
    }
    buttons
}

fn modifiers_of(event: &NSEvent) -> u32 {
    let flags = event.modifierFlags();
    let mut mods = 0u32;
    if flags.contains(NSEventModifierFlags::Option) {
        mods |= MOD_ALT;
    }
    if flags.contains(NSEventModifierFlags::Control) {
        mods |= MOD_CTRL;
    }
    if flags.contains(NSEventModifierFlags::Shift) {
        mods |= MOD_SHIFT;
    }
    if flags.contains(NSEventModifierFlags::Command) {
        mods |= MOD_SUPER;
    }
    if flags.contains(NSEventModifierFlags::NumericPad) {
        mods |= MOD_KEYPAD;
    }
    mods
}

fn scroll_phase(event: &NSEvent) -> u8 {
    let momentum = event.momentumPhase();
    if matches!(
        momentum,
        NSEventPhase::Began | NSEventPhase::Changed | NSEventPhase::Stationary
    ) {
        return PHASE_MOMENTUM;
    }
    if matches!(momentum, NSEventPhase::Ended | NSEventPhase::Cancelled) {
        return PHASE_ENDED;
    }
    let phase = event.phase();
    match phase {
        NSEventPhase::Began | NSEventPhase::Changed | NSEventPhase::Stationary => PHASE_ONGOING,
        NSEventPhase::Ended | NSEventPhase::Cancelled => PHASE_ENDED,
        _ => PHASE_NONE,
    }
}

fn map_key_code(mac_key_code: u16, ch: Option<char>) -> u8 {
    match mac_key_code {
        0x24 | 0x4C => 0x0D,
        0x30 => 0x09,
        0x31 => 0x20,
        0x33 => 0x08,
        0x35 => 0x1B,
        0x75 => 0x2E,
        0x7B => 0x25,
        0x7C => 0x27,
        0x7D => 0x28,
        0x7E => 0x26,
        0x73 => 0x24,
        0x77 => 0x23,
        0x74 => 0x21,
        0x79 => 0x22,
        0x7A => 0x70,
        0x78 => 0x71,
        0x63 => 0x72,
        0x76 => 0x73,
        0x60 => 0x74,
        0x61 => 0x75,
        0x62 => 0x76,
        0x64 => 0x77,
        0x65 => 0x78,
        0x6D => 0x79,
        0x67 => 0x7A,
        0x6F => 0x7B,
        _ => match ch {
            Some(c @ 'a'..='z') => (c as u8).to_ascii_uppercase(),
            Some(c @ 'A'..='Z') => c as u8,
            Some(c @ '0'..='9') => c as u8,
            Some('-') => 0x6B,
            Some('=') => 0x81,
            Some('[') => 0x84,
            Some(']') => 0x85,
            Some('\\') => 0x86,
            Some(';') => 0x7F,
            Some('\'') => 0x7D,
            Some(',') => 0x6D,
            Some('.') => 0x6E,
            Some('/') => 0x6C,
            Some('`') => 0x8C,
            Some(' ') => 0x20,
            _ => 0x00,
        },
    }
}

pub fn run_on_main_thread(task: impl FnOnce() + Send + 'static) {
    use block2::RcBlock;
    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async(queue: *const c_void, block: *const c_void);
    }
    let cell = std::sync::Mutex::new(Some(task));
    let carried = crate::counted::carried();
    let block = RcBlock::new(move || {
        let _counting = carried.enter();
        if let Some(run) = cell.lock().unwrap_or_else(|e| e.into_inner()).take() {
            run();
        }
    });
    let raw: *const block2::Block<dyn Fn()> = &*block;
    unsafe {
        dispatch_async(&raw const _dispatch_main_q, raw.cast());
    }
}

pub fn make_ns_string(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}
