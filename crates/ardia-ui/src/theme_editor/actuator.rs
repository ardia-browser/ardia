use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFRetained, CFType};

use crate::sidebar::motion_clock;

unsafe extern "C" {
    fn CFArrayGetCount(array: &CFType) -> isize;
    fn CFArrayGetValueAtIndex(array: &CFType, index: isize) -> *const c_void;
}

type Devices = unsafe extern "C" fn() -> *mut CFType;
type DeviceId = unsafe extern "C" fn(*const c_void, *mut u64) -> i32;
type Create = unsafe extern "C" fn(u64) -> *mut CFType;
type Open = unsafe extern "C" fn(&CFType) -> i32;
type Actuate = unsafe extern "C" fn(&CFType, i32, u32, f32, f32) -> i32;

struct Driver {
    devices: Devices,
    device_id: DeviceId,
    create: Create,
    open: Open,
    actuate: Actuate,
}

impl Driver {
    fn load() -> Option<Self> {
        let library = unsafe {
            libc::dlopen(
                c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport"
                    .as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_LAZY,
            )
        };
        if library.is_null() {
            return None;
        }
        macro_rules! symbol {
            ($name:literal, $signature:ty) => {{
                let address = NonNull::new(unsafe { libc::dlsym(library, $name.as_ptr()) })?;
                unsafe { std::mem::transmute::<*mut c_void, $signature>(address.as_ptr()) }
            }};
        }
        Some(Self {
            devices: symbol!(c"MTDeviceCreateList", Devices),
            device_id: symbol!(c"MTDeviceGetDeviceID", DeviceId),
            create: symbol!(c"MTActuatorCreateFromDeviceID", Create),
            open: symbol!(c"MTActuatorOpen", Open),
            actuate: symbol!(c"MTActuatorActuate", Actuate),
        })
    }

    fn connect(&self) -> Option<CFRetained<CFType>> {
        let list = NonNull::new(unsafe { (self.devices)() })?;
        let devices = unsafe { CFRetained::from_raw(list) };
        let mut actuators = (0..unsafe { CFArrayGetCount(&devices) }).filter_map(|index| {
            let device = unsafe { CFArrayGetValueAtIndex(&devices, index) };
            let mut id = 0;
            if device.is_null() || unsafe { (self.device_id)(device, &mut id) } != 0 {
                return None;
            }
            let raw = NonNull::new(unsafe { (self.create)(id) })?;
            let actuator = unsafe { CFRetained::from_raw(raw) };
            (unsafe { (self.open)(&actuator) } == 0).then_some(actuator)
        });
        let first = actuators.next()?;
        actuators.next().is_none().then_some(first)
    }
}

#[derive(Default)]
struct Actuator {
    opened: Option<CFRetained<CFType>>,
    last_attempt: Option<Instant>,
}

pub(super) fn click(level: f64) -> bool {
    if unsafe { libc::pthread_main_np() } == 0 {
        return false;
    }
    let strength = if level < 1. / 3. {
        3
    } else if level < 2. / 3. {
        4
    } else {
        6
    };
    static DRIVER: OnceLock<Option<Driver>> = OnceLock::new();
    thread_local! {
        static ACTUATOR: RefCell<Actuator> = RefCell::default();
    }
    let Some(driver) = DRIVER.get_or_init(Driver::load) else {
        return false;
    };
    ACTUATOR.with_borrow_mut(|state| {
        if state.opened.is_none() {
            if state
                .last_attempt
                .is_some_and(|last| motion_clock::since(last) < Duration::from_secs(2))
            {
                return false;
            }
            state.last_attempt = Some(motion_clock::now());
            state.opened = driver.connect();
        }
        let Some(actuator) = &state.opened else {
            return false;
        };
        if unsafe { (driver.actuate)(actuator, strength, 0, 0., 0.) } == 0 {
            return true;
        }
        state.opened = None;
        false
    })
}
