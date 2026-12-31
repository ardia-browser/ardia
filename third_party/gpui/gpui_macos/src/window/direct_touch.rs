use super::{MacWindowState, gesture_present};
use gpui::{Pixels, PlatformInput, Point, TouchEvent, TouchId, TouchPhase, point, px};
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_foundation::{NSInteger, NSPoint, NSUInteger};
use parking_lot::Mutex;
use std::{
    cell::RefCell,
    ffi::{CStr, c_void},
    ptr,
    rc::{Rc, Weak},
    sync::atomic::{AtomicPtr, Ordering},
};

const STATE_IVAR: &CStr = c"directTouchState";

const GESTURE_POSSIBLE: NSInteger = 0;
const GESTURE_BEGAN: NSInteger = 1;
const GESTURE_CHANGED: NSInteger = 2;
const GESTURE_ENDED: NSInteger = 3;
const GESTURE_CANCELLED: NSInteger = 4;
const GESTURE_FAILED: NSInteger = 5;

const TOUCH_TYPE_DIRECT: NSInteger = 0;
const TOUCH_TYPE_MASK_DIRECT: NSUInteger = 1 << 0;

const TOUCH_PHASE_BEGAN: NSUInteger = 1 << 0;
const TOUCH_PHASE_MOVED: NSUInteger = 1 << 1;
const TOUCH_PHASE_ENDED: NSUInteger = 1 << 3;
const TOUCH_PHASE_CANCELLED: NSUInteger = 1 << 4;

static RECOGNIZER_CLASS: AtomicPtr<AnyClass> = AtomicPtr::new(ptr::null_mut());

#[derive(Clone)]
struct ObjCIdentity(Retained<AnyObject>);

impl PartialEq for ObjCIdentity {
    fn eq(&self, other: &Self) -> bool {
        if ptr::eq(Retained::as_ptr(&self.0), Retained::as_ptr(&other.0)) {
            return true;
        }
        let equal: Bool = unsafe { msg_send![&*self.0, isEqual: &*other.0] };
        equal.as_bool()
    }
}

struct ActiveTouch<K> {
    key: K,
    id: TouchId,
    position: Point<Pixels>,
}

struct DirectTouchMap<K> {
    active: Vec<ActiveTouch<K>>,
    next_id: u64,
}

impl<K: PartialEq> DirectTouchMap<K> {
    fn new() -> Self {
        Self {
            active: Vec::new(),
            next_id: 0,
        }
    }

    fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    fn began(&mut self, key: K, position: Point<Pixels>) -> Vec<TouchEvent> {
        let mut out = Vec::with_capacity(2);
        if let Some(index) = self.active.iter().position(|touch| touch.key == key) {
            let previous = self.active.remove(index);
            out.push(TouchEvent {
                id: previous.id,
                phase: TouchPhase::Cancelled,
                position: previous.position,
                ..Default::default()
            });
        }
        self.next_id += 1;
        let id = TouchId(self.next_id);
        self.active.push(ActiveTouch { key, id, position });
        out.push(TouchEvent {
            id,
            phase: TouchPhase::Started,
            position,
            ..Default::default()
        });
        out
    }

    fn moved(&mut self, key: &K, position: Point<Pixels>) -> Option<TouchEvent> {
        let touch = self.active.iter_mut().find(|touch| &touch.key == key)?;
        touch.position = position;
        Some(TouchEvent {
            id: touch.id,
            phase: TouchPhase::Moved,
            position,
            ..Default::default()
        })
    }

    fn ended(&mut self, key: &K, position: Point<Pixels>) -> Option<TouchEvent> {
        let index = self.active.iter().position(|touch| &touch.key == key)?;
        let touch = self.active.remove(index);
        Some(TouchEvent {
            id: touch.id,
            phase: TouchPhase::Ended,
            position,
            ..Default::default()
        })
    }

    fn cancelled(&mut self, key: &K, position: Point<Pixels>) -> Option<TouchEvent> {
        let index = self.active.iter().position(|touch| &touch.key == key)?;
        let touch = self.active.remove(index);
        Some(TouchEvent {
            id: touch.id,
            phase: TouchPhase::Cancelled,
            position,
            ..Default::default()
        })
    }

    fn cancel_all(&mut self) -> Vec<TouchEvent> {
        self.active
            .drain(..)
            .map(|touch| TouchEvent {
                id: touch.id,
                phase: TouchPhase::Cancelled,
                position: touch.position,
                ..Default::default()
            })
            .collect()
    }
}

struct RecognizerState {
    window_state: Weak<Mutex<MacWindowState>>,
    touches: RefCell<DirectTouchMap<ObjCIdentity>>,
}

fn convert_touch_position(location_in_view: NSPoint, view_height: f64) -> Point<Pixels> {
    point(
        px(location_in_view.x as f32),
        px((view_height - location_in_view.y) as f32),
    )
}

fn phase_from_objc(raw: NSUInteger) -> Option<TouchPhase> {
    if raw & TOUCH_PHASE_BEGAN != 0 {
        Some(TouchPhase::Started)
    } else if raw & TOUCH_PHASE_MOVED != 0 {
        Some(TouchPhase::Moved)
    } else if raw & TOUCH_PHASE_ENDED != 0 {
        Some(TouchPhase::Ended)
    } else if raw & TOUCH_PHASE_CANCELLED != 0 {
        Some(TouchPhase::Cancelled)
    } else {
        None
    }
}

pub(crate) unsafe fn register_class() {
    if !RECOGNIZER_CLASS.load(Ordering::Acquire).is_null() {
        return;
    }
    let class = if let Some(mut decl) =
        ClassBuilder::new(c"GPUIDirectTouchRecognizer", class!(NSGestureRecognizer))
    {
        decl.add_ivar::<*mut c_void>(STATE_IVAR);
        unsafe {
            decl.add_method(sel!(dealloc), dealloc_recognizer as extern "C" fn(_, Sel));
            decl.add_method(sel!(reset), handle_reset as extern "C" fn(_, Sel));
            decl.add_method(
                sel!(touchesBeganWithEvent:),
                handle_touches_began as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(touchesMovedWithEvent:),
                handle_touches_moved as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(touchesEndedWithEvent:),
                handle_touches_ended as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(touchesCancelledWithEvent:),
                handle_touches_cancelled as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(mouseDown:),
                fail_on_mouse as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(rightMouseDown:),
                fail_on_mouse as extern "C" fn(_, Sel, *mut AnyObject),
            );
            decl.add_method(
                sel!(otherMouseDown:),
                fail_on_mouse as extern "C" fn(_, Sel, *mut AnyObject),
            );
        }
        decl.register() as *const AnyClass
    } else {
        AnyClass::get(c"GPUIDirectTouchRecognizer").map_or(ptr::null(), |class| class)
    };
    RECOGNIZER_CLASS.store(class.cast_mut(), Ordering::Release);
}

pub(crate) unsafe fn attach(view: *mut AnyObject, window_state: &Rc<Mutex<MacWindowState>>) {
    let class = RECOGNIZER_CLASS.load(Ordering::Acquire).cast_const();
    if class.is_null() || view.is_null() {
        return;
    }
    unsafe {
        let recognizer: *mut AnyObject = msg_send![class, alloc];
        let recognizer: *mut AnyObject = msg_send![
            recognizer,
            initWithTarget: ptr::null::<AnyObject>(),
            action: Option::<Sel>::None
        ];
        if recognizer.is_null() {
            return;
        }
        let supports_allowed: Bool =
            msg_send![recognizer, respondsToSelector: sel!(setAllowedTouchTypes:)];
        if !supports_allowed.as_bool() {
            let _: () = msg_send![recognizer, release];
            return;
        }
        let state = Box::new(RecognizerState {
            window_state: Rc::downgrade(window_state),
            touches: RefCell::new(DirectTouchMap::new()),
        });
        (*recognizer)
            .class()
            .instance_variable(STATE_IVAR)
            .expect("direct touch recognizer state ivar")
            .load_ptr::<*mut c_void>(&*recognizer)
            .write(Box::into_raw(state).cast());
        let _: () = msg_send![recognizer, setAllowedTouchTypes: TOUCH_TYPE_MASK_DIRECT];
        let _: () = msg_send![recognizer, setDelaysPrimaryMouseButtonEvents: Bool::YES];
        let _: () = msg_send![view, addGestureRecognizer: recognizer];
        let _: () = msg_send![recognizer, release];
    }
}

unsafe fn state_of(this: &AnyObject) -> Option<&RecognizerState> {
    unsafe {
        let ivar = this.class().instance_variable(STATE_IVAR)?;
        let raw = *ivar.load_ptr::<*mut c_void>(this);
        raw.cast::<RecognizerState>().as_ref()
    }
}

unsafe fn take_state(this: &AnyObject) -> Option<Box<RecognizerState>> {
    unsafe {
        let ivar = this.class().instance_variable(STATE_IVAR)?;
        let slot = ivar.load_ptr::<*mut c_void>(this);
        let raw = *slot;
        *slot = ptr::null_mut();
        (!raw.is_null()).then(|| Box::from_raw(raw.cast()))
    }
}

unsafe fn touch_hits_recognizer_view(touch: &AnyObject, recognizer_view: *mut AnyObject) -> bool {
    if recognizer_view.is_null() {
        return false;
    }
    unsafe {
        let loc_in_view: NSPoint = msg_send![touch, locationInView: recognizer_view];
        let superview: *mut AnyObject = msg_send![recognizer_view, superview];
        let hit_point: NSPoint = if superview.is_null() {
            loc_in_view
        } else {
            msg_send![recognizer_view, convertPoint: loc_in_view, toView: superview]
        };
        let hit: *mut AnyObject = msg_send![recognizer_view, hitTest: hit_point];
        hit == recognizer_view
    }
}

unsafe fn extract_direct_touches(
    native_event: *mut AnyObject,
    native_view: *mut AnyObject,
    view_height: f64,
    recognizer_view: *mut AnyObject,
    filter_hit_on_began: bool,
) -> Vec<(ObjCIdentity, TouchPhase, Point<Pixels>)> {
    if native_event.is_null() || native_view.is_null() {
        return Vec::new();
    }
    unsafe {
        let has_all_touches: Bool = msg_send![native_event, respondsToSelector: sel!(allTouches)];
        if !has_all_touches.as_bool() {
            return Vec::new();
        }
        let set: *mut AnyObject = msg_send![native_event, allTouches];
        if set.is_null() {
            return Vec::new();
        }
        let all: *mut AnyObject = msg_send![set, allObjects];
        if all.is_null() {
            return Vec::new();
        }
        let count: NSUInteger = msg_send![all, count];
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            let touch: *mut AnyObject = msg_send![all, objectAtIndex: index];
            if touch.is_null() {
                continue;
            }
            let touch_ref = &*touch;
            let has_type: Bool = msg_send![touch_ref, respondsToSelector: sel!(type)];
            if !has_type.as_bool() {
                continue;
            }
            let touch_type: NSInteger = msg_send![touch_ref, type];
            if touch_type != TOUCH_TYPE_DIRECT {
                continue;
            }
            let raw_phase: NSUInteger = msg_send![touch_ref, phase];
            let Some(phase) = phase_from_objc(raw_phase) else {
                continue;
            };
            if filter_hit_on_began
                && phase == TouchPhase::Started
                && !touch_hits_recognizer_view(touch_ref, recognizer_view)
            {
                continue;
            }
            let identity: Option<Retained<AnyObject>> = msg_send![touch_ref, identity];
            let Some(identity) = identity else {
                continue;
            };
            let loc: NSPoint = msg_send![touch_ref, locationInView: native_view];
            out.push((
                ObjCIdentity(identity),
                phase,
                convert_touch_position(loc, view_height),
            ));
        }
        out
    }
}

fn dispatch_touch_events(
    window_state: &Rc<Mutex<MacWindowState>>,
    native_event: *mut AnyObject,
    events: Vec<TouchEvent>,
) {
    for touch in events {
        let lock = window_state.lock();
        gesture_present::dispatch_event(
            window_state,
            lock,
            native_event,
            PlatformInput::Touch(touch),
            None,
        );
    }
}

extern "C" fn fail_on_mouse(this: &AnyObject, _: Sel, _: *mut AnyObject) {
    unsafe {
        let current: NSInteger = msg_send![this, state];
        if current == GESTURE_POSSIBLE {
            let _: () = msg_send![this, setState: GESTURE_FAILED];
        }
    }
}

extern "C" fn handle_touches_began(this: &AnyObject, _: Sel, native_event: *mut AnyObject) {
    let Some(state) = (unsafe { state_of(this) }) else {
        return;
    };
    let Some(window_state) = state.window_state.upgrade() else {
        return;
    };
    let (native_view, view_height) = {
        let lock = window_state.lock();
        (lock.native_view.as_ptr(), lock.view_frame().size.height)
    };
    let recognizer_view: *mut AnyObject = unsafe { msg_send![this, view] };
    let samples = unsafe {
        extract_direct_touches(
            native_event,
            native_view,
            view_height,
            recognizer_view,
            true,
        )
    };
    let mut events = Vec::new();
    {
        let mut touches = state.touches.borrow_mut();
        for (identity, phase, position) in samples {
            if phase == TouchPhase::Started {
                events.extend(touches.began(identity, position));
            }
        }
    }
    if events.is_empty() {
        if state.touches.borrow().is_empty() {
            unsafe {
                let current: NSInteger = msg_send![this, state];
                if current == GESTURE_POSSIBLE {
                    let _: () = msg_send![this, setState: GESTURE_FAILED];
                }
            }
        }
        return;
    }
    unsafe {
        let current: NSInteger = msg_send![this, state];
        if current == GESTURE_POSSIBLE {
            let _: () = msg_send![this, setState: GESTURE_BEGAN];
        }
    }
    dispatch_touch_events(&window_state, native_event, events);
}

extern "C" fn handle_touches_moved(this: &AnyObject, _: Sel, native_event: *mut AnyObject) {
    let Some(state) = (unsafe { state_of(this) }) else {
        return;
    };
    let Some(window_state) = state.window_state.upgrade() else {
        return;
    };
    let (native_view, view_height) = {
        let lock = window_state.lock();
        (lock.native_view.as_ptr(), lock.view_frame().size.height)
    };
    let recognizer_view: *mut AnyObject = unsafe { msg_send![this, view] };
    let samples = unsafe {
        extract_direct_touches(
            native_event,
            native_view,
            view_height,
            recognizer_view,
            false,
        )
    };
    let mut events = Vec::new();
    {
        let mut touches = state.touches.borrow_mut();
        for (identity, phase, position) in samples {
            if phase == TouchPhase::Moved
                && let Some(event) = touches.moved(&identity, position)
            {
                events.push(event);
            }
        }
    }
    if events.is_empty() {
        return;
    }
    unsafe {
        let current: NSInteger = msg_send![this, state];
        if current == GESTURE_BEGAN || current == GESTURE_CHANGED {
            let _: () = msg_send![this, setState: GESTURE_CHANGED];
        }
    }
    dispatch_touch_events(&window_state, native_event, events);
}

extern "C" fn handle_touches_ended(this: &AnyObject, _: Sel, native_event: *mut AnyObject) {
    let Some(state) = (unsafe { state_of(this) }) else {
        return;
    };
    let Some(window_state) = state.window_state.upgrade() else {
        return;
    };
    let (native_view, view_height) = {
        let lock = window_state.lock();
        (lock.native_view.as_ptr(), lock.view_frame().size.height)
    };
    let recognizer_view: *mut AnyObject = unsafe { msg_send![this, view] };
    let samples = unsafe {
        extract_direct_touches(
            native_event,
            native_view,
            view_height,
            recognizer_view,
            false,
        )
    };
    let mut events = Vec::new();
    let remaining_empty = {
        let mut touches = state.touches.borrow_mut();
        for (identity, phase, position) in samples {
            if phase == TouchPhase::Ended
                && let Some(event) = touches.ended(&identity, position)
            {
                events.push(event);
            } else if phase == TouchPhase::Cancelled
                && let Some(event) = touches.cancelled(&identity, position)
            {
                events.push(event);
            }
        }
        touches.is_empty()
    };
    if !events.is_empty() {
        dispatch_touch_events(&window_state, native_event, events);
    }
    if remaining_empty {
        unsafe {
            let current: NSInteger = msg_send![this, state];
            if current == GESTURE_BEGAN || current == GESTURE_CHANGED {
                let _: () = msg_send![this, setState: GESTURE_ENDED];
            }
        }
    }
}

extern "C" fn handle_touches_cancelled(this: &AnyObject, _: Sel, native_event: *mut AnyObject) {
    let Some(state) = (unsafe { state_of(this) }) else {
        return;
    };
    let Some(window_state) = state.window_state.upgrade() else {
        state.touches.borrow_mut().cancel_all();
        return;
    };
    let events = state.touches.borrow_mut().cancel_all();
    if !events.is_empty() {
        dispatch_touch_events(&window_state, native_event, events);
    }
    unsafe {
        let current: NSInteger = msg_send![this, state];
        if current == GESTURE_BEGAN || current == GESTURE_CHANGED {
            let _: () = msg_send![this, setState: GESTURE_CANCELLED];
        } else if current == GESTURE_POSSIBLE {
            let _: () = msg_send![this, setState: GESTURE_FAILED];
        }
    }
}

extern "C" fn handle_reset(this: &AnyObject, _: Sel) {
    if let Some(state) = unsafe { state_of(this) } {
        let events = state.touches.borrow_mut().cancel_all();
        if !events.is_empty()
            && let Some(window_state) = state.window_state.upgrade()
        {
            dispatch_touch_events(&window_state, ptr::null_mut(), events);
        }
    }
    unsafe {
        let _: () = msg_send![super(this, class!(NSGestureRecognizer)), reset];
    }
}

extern "C" fn dealloc_recognizer(this: &AnyObject, _: Sel) {
    unsafe {
        drop(take_state(this));
        let _: () = msg_send![super(this, class!(NSGestureRecognizer)), dealloc];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_finger_tap_and_scroll_drag_keep_stable_id() {
        let mut map = DirectTouchMap::new();
        let started = map.began(1u32, point(px(100.), px(50.)));
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].id, TouchId(1));
        assert_eq!(started[0].phase, TouchPhase::Started);
        assert_eq!(started[0].position, point(px(100.), px(50.)));

        let moved = map.moved(&1u32, point(px(100.), px(80.))).unwrap();
        assert_eq!(moved.id, TouchId(1));
        assert_eq!(moved.phase, TouchPhase::Moved);
        assert_eq!(moved.position, point(px(100.), px(80.)));

        let ended = map.ended(&1u32, point(px(100.), px(90.))).unwrap();
        assert_eq!(ended.id, TouchId(1));
        assert_eq!(ended.phase, TouchPhase::Ended);
        assert!(map.is_empty());
        assert!(map.ended(&1u32, point(px(100.), px(90.))).is_none());
    }

    #[test]
    fn multi_touch_and_cancel_all_end_every_active_finger_once() {
        let mut map = DirectTouchMap::new();
        let a = map.began(10u32, point(px(10.), px(20.)));
        let b = map.began(20u32, point(px(30.), px(40.)));
        assert_ne!(a[0].id, b[0].id);

        let cancelled = map.cancel_all();
        assert_eq!(cancelled.len(), 2);
        assert!(
            cancelled
                .iter()
                .all(|event| event.phase == TouchPhase::Cancelled)
        );
        assert!(map.is_empty());
        assert!(map.cancel_all().is_empty());
    }

    #[test]
    fn repeated_began_cancels_previous_touch_for_same_key() {
        let mut map = DirectTouchMap::new();
        let first = map.began(7u32, point(px(1.), px(2.)));
        let second = map.began(7u32, point(px(3.), px(4.)));
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].id, first[0].id);
        assert_eq!(second[0].phase, TouchPhase::Cancelled);
        assert_eq!(second[1].id, TouchId(2));
        assert_eq!(second[1].phase, TouchPhase::Started);
    }

    #[test]
    fn converts_bottom_left_appkit_touch_coordinates_to_top_left_gpui() {
        let converted = convert_touch_position(NSPoint::new(185.0, 266.0), 340.0);
        assert_eq!(converted, point(px(185.0), px(74.0)));
    }
}
