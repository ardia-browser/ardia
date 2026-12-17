#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub timestamp: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: f64,
    pub altitude: Option<f64>,
    pub altitude_accuracy: Option<f64>,
    pub heading: Option<f64>,
    pub speed: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub timestamp: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub horizontal_accuracy: f64,
    pub altitude: f64,
    pub vertical_accuracy: f64,
    pub course: f64,
    pub speed: f64,
}

pub fn position_from_sample(sample: Sample) -> Option<Position> {
    if !sample.timestamp.is_finite()
        || !sample.latitude.is_finite()
        || !sample.longitude.is_finite()
        || !sample.horizontal_accuracy.is_finite()
        || sample.horizontal_accuracy < 0.0
    {
        return None;
    }
    let has_altitude = sample.vertical_accuracy.is_finite()
        && sample.vertical_accuracy >= 0.0
        && sample.altitude.is_finite();
    let heading = (sample.course.is_finite() && sample.course >= 0.0).then_some(sample.course);
    let speed = (sample.speed.is_finite() && sample.speed >= 0.0).then_some(sample.speed);
    Some(Position {
        timestamp: sample.timestamp,
        latitude: sample.latitude,
        longitude: sample.longitude,
        accuracy: sample.horizontal_accuracy,
        altitude: has_altitude.then_some(sample.altitude),
        altitude_accuracy: has_altitude.then_some(sample.vertical_accuracy),
        heading,
        speed,
    })
}

pub fn is_denied_status(status: i32) -> bool {
    matches!(status, 1 | 2)
}

pub fn is_authorized_status(status: i32) -> bool {
    status >= 3
}

pub fn is_transient_location_error(domain: &str, code: isize) -> bool {
    domain == "kCLErrorDomain" && code == 0
}

#[derive(Default)]
struct Tracker<T: Copy + PartialEq> {
    active: Vec<T>,
    high_accuracy: Vec<T>,
}

impl<T: Copy + PartialEq> Tracker<T> {
    fn start(&mut self, manager: T) {
        if !self.active.contains(&manager) {
            self.active.push(manager);
        }
    }

    fn stop(&mut self, manager: T) -> bool {
        self.active.retain(|item| *item != manager);
        self.high_accuracy.retain(|item| *item != manager);
        self.active.is_empty()
    }

    fn set_high_accuracy(&mut self, manager: T, enable: bool) -> bool {
        if enable {
            if !self.high_accuracy.contains(&manager) {
                self.high_accuracy.push(manager);
            }
        } else {
            self.high_accuracy.retain(|item| *item != manager);
        }
        self.wants_high_accuracy()
    }

    fn wants_high_accuracy(&self) -> bool {
        !self.high_accuracy.is_empty()
    }

    fn active_list(&self) -> Vec<T> {
        self.active.clone()
    }

    fn is_active(&self) -> bool {
        !self.active.is_empty()
    }

    fn clear(&mut self) {
        self.active.clear();
        self.high_accuracy.clear();
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ffi::{CString, c_char, c_int, c_void};

    use objc2::encode::{Encode, Encoding};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{AllocAnyThread, MainThreadMarker, class, define_class, msg_send};
    use objc2_foundation::{NSArray, NSDate, NSError};
    use objc2_web_kit::WKWebViewConfiguration;

    use super::{
        Position, Sample, Tracker, is_authorized_status, is_denied_status,
        is_transient_location_error, position_from_sample,
    };

    #[link(name = "CoreLocation", kind = "framework")]
    unsafe extern "C" {
        static kCLLocationAccuracyBest: f64;
        static kCLLocationAccuracyHundredMeters: f64;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Coordinate2D {
        latitude: f64,
        longitude: f64,
    }

    unsafe impl Encode for Coordinate2D {
        const ENCODING: Encoding =
            Encoding::Struct("CLLocationCoordinate2D", &[f64::ENCODING, f64::ENCODING]);
    }

    #[repr(C)]
    struct ProviderBase {
        version: c_int,
        client_info: *const c_void,
    }

    #[repr(C)]
    struct ProviderV1 {
        base: ProviderBase,
        start_updating: unsafe extern "C" fn(*const c_void, *const c_void),
        stop_updating: unsafe extern "C" fn(*const c_void, *const c_void),
        set_enable_high_accuracy: unsafe extern "C" fn(*const c_void, bool, *const c_void),
    }

    unsafe impl Sync for ProviderV1 {}

    static PROVIDER: ProviderV1 = ProviderV1 {
        base: ProviderBase {
            version: 1,
            client_info: std::ptr::null(),
        },
        start_updating: on_start_updating,
        stop_updating: on_stop_updating,
        set_enable_high_accuracy: on_set_high_accuracy,
    };

    type GetGeolocationManager = unsafe extern "C" fn(*const c_void) -> *const c_void;
    type SetProvider = unsafe extern "C" fn(*const c_void, *const ProviderBase);
    type CreatePosition = unsafe extern "C" fn(
        f64,
        f64,
        f64,
        f64,
        bool,
        f64,
        bool,
        f64,
        bool,
        f64,
        bool,
        f64,
    ) -> *const c_void;
    type DidChangePosition = unsafe extern "C" fn(*const c_void, *const c_void);
    type DidFail = unsafe extern "C" fn(*const c_void);
    type DidFailWithMessage = unsafe extern "C" fn(*const c_void, *const c_void);
    type MakeString = unsafe extern "C" fn(*const c_char) -> *const c_void;
    type Release = unsafe extern "C" fn(*const c_void);

    struct WebKitApi {
        get_manager: GetGeolocationManager,
        set_provider: SetProvider,
        create_position: CreatePosition,
        did_change_position: DidChangePosition,
        did_fail: DidFail,
        did_fail_with_message: Option<DidFailWithMessage>,
        make_string: Option<MakeString>,
        release: Release,
    }

    fn webkit_symbol(name: &str) -> Option<*mut c_void> {
        let path = CString::new("/System/Library/Frameworks/WebKit.framework/WebKit").ok()?;
        let name = CString::new(name).ok()?;
        unsafe {
            let image = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
            if image.is_null() {
                return None;
            }
            let found = libc::dlsym(image, name.as_ptr());
            (!found.is_null()).then_some(found)
        }
    }

    fn load_api() -> Option<WebKitApi> {
        let get_manager = webkit_symbol("WKContextGetGeolocationManager")?;
        let set_provider = webkit_symbol("WKGeolocationManagerSetProvider")?;
        let create_position = webkit_symbol("WKGeolocationPositionCreate_b")?;
        let did_change_position = webkit_symbol("WKGeolocationManagerProviderDidChangePosition")?;
        let did_fail = webkit_symbol("WKGeolocationManagerProviderDidFailToDeterminePosition")?;
        let release = webkit_symbol("WKRelease")?;
        let did_fail_with_message =
            webkit_symbol("WKGeolocationManagerProviderDidFailToDeterminePositionWithErrorMessage");
        let make_string = webkit_symbol("WKStringCreateWithUTF8CString");
        unsafe {
            Some(WebKitApi {
                get_manager: std::mem::transmute::<*mut c_void, GetGeolocationManager>(get_manager),
                set_provider: std::mem::transmute::<*mut c_void, SetProvider>(set_provider),
                create_position: std::mem::transmute::<*mut c_void, CreatePosition>(
                    create_position,
                ),
                did_change_position: std::mem::transmute::<*mut c_void, DidChangePosition>(
                    did_change_position,
                ),
                did_fail: std::mem::transmute::<*mut c_void, DidFail>(did_fail),
                did_fail_with_message: did_fail_with_message
                    .map(|p| std::mem::transmute::<*mut c_void, DidFailWithMessage>(p)),
                make_string: make_string.map(|p| std::mem::transmute::<*mut c_void, MakeString>(p)),
                release: std::mem::transmute::<*mut c_void, Release>(release),
            })
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ArdiaWebKitGeolocationDelegate"]
        pub(crate) struct LocationDelegate;

        unsafe impl NSObjectProtocol for LocationDelegate {}

        impl LocationDelegate {
            #[unsafe(method(locationManager:didUpdateLocations:))]
            fn did_update(&self, _manager: &AnyObject, locations: &NSArray<AnyObject>) {
                let count = locations.count();
                if count == 0 {
                    return;
                }
                let latest = locations.objectAtIndex(count - 1);
                if let Some(position) = read_location(&latest) {
                    deliver_to_active(position);
                }
            }

            #[unsafe(method(locationManager:didFailWithError:))]
            fn did_fail(&self, _manager: &AnyObject, error: &NSError) {
                let domain = error.domain().to_string();
                if is_transient_location_error(&domain, error.code()) {
                    return;
                }
                let message = error.localizedDescription().to_string();
                fail_all_active(&message);
            }

            #[unsafe(method(locationManagerDidChangeAuthorization:))]
            fn authorization_changed(&self, manager: &AnyObject) {
                if !TRACKER.with(|tracker| tracker.borrow().is_active()) {
                    return;
                }
                let enabled: Bool =
                    unsafe { msg_send![class!(CLLocationManager), locationServicesEnabled] };
                let status: i32 = unsafe { msg_send![manager, authorizationStatus] };
                if !enabled.as_bool() || is_denied_status(status) {
                    fail_all_active("Location access is disabled.");
                    return;
                }
                if is_authorized_status(status) {
                    let _: () = unsafe { msg_send![manager, startUpdatingLocation] };
                }
            }
        }
    );

    #[cfg(any(test, feature = "test-hooks"))]
    pub type TestSource = Box<dyn Fn(bool) -> Result<Position, String>>;

    thread_local! {
        static ATTACHED: RefCell<Vec<*const c_void>> = const { RefCell::new(Vec::new()) };
        static TRACKER: RefCell<Tracker<*const c_void>> = RefCell::new(Tracker::default());
        static MANAGER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
        static DELEGATE: RefCell<Option<Retained<LocationDelegate>>> = const { RefCell::new(None) };
        #[cfg(any(test, feature = "test-hooks"))]
        static TEST_SOURCE: RefCell<Option<TestSource>> = const { RefCell::new(None) };
    }

    fn background() -> bool {
        std::env::var_os("ARDIA_BACKGROUND").is_some_and(|v| !v.is_empty() && v != "0")
    }

    fn accuracy_value(high_accuracy: bool) -> f64 {
        unsafe {
            if high_accuracy {
                kCLLocationAccuracyBest
            } else {
                kCLLocationAccuracyHundredMeters
            }
        }
    }

    fn read_location(location: &AnyObject) -> Option<Position> {
        unsafe {
            let coord: Coordinate2D = msg_send![location, coordinate];
            let horizontal_accuracy: f64 = msg_send![location, horizontalAccuracy];
            let altitude: f64 = msg_send![location, altitude];
            let vertical_accuracy: f64 = msg_send![location, verticalAccuracy];
            let course: f64 = msg_send![location, course];
            let speed: f64 = msg_send![location, speed];
            let date: Option<Retained<NSDate>> = msg_send![location, timestamp];
            let timestamp = date.map_or(0.0, |d| d.timeIntervalSince1970());
            position_from_sample(Sample {
                timestamp,
                latitude: coord.latitude,
                longitude: coord.longitude,
                horizontal_accuracy,
                altitude,
                vertical_accuracy,
                course,
                speed,
            })
        }
    }

    fn with_manager<T>(run: impl FnOnce(&AnyObject) -> T) -> Option<T> {
        MainThreadMarker::new()?;
        MANAGER.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                let manager: Option<Retained<AnyObject>> =
                    unsafe { msg_send![class!(CLLocationManager), new] };
                if let Some(manager) = &manager {
                    let delegate: Retained<LocationDelegate> =
                        unsafe { msg_send![LocationDelegate::alloc(), init] };
                    let _: () = unsafe { msg_send![&**manager, setDelegate: &*delegate] };
                    DELEGATE.with(|kept| *kept.borrow_mut() = Some(delegate));
                }
                *slot = manager;
            }
            slot.as_deref().map(run)
        })
    }

    fn deliver_position(manager: *const c_void, position: Position) {
        let Some(api) = load_api() else {
            return;
        };
        unsafe {
            let built = (api.create_position)(
                position.timestamp,
                position.latitude,
                position.longitude,
                position.accuracy,
                position.altitude.is_some(),
                position.altitude.unwrap_or(0.0),
                position.altitude_accuracy.is_some(),
                position.altitude_accuracy.unwrap_or(0.0),
                position.heading.is_some(),
                position.heading.unwrap_or(0.0),
                position.speed.is_some(),
                position.speed.unwrap_or(0.0),
            );
            if !built.is_null() {
                (api.did_change_position)(manager, built);
                (api.release)(built);
            }
        }
    }

    fn deliver_to_active(position: Position) {
        let managers = TRACKER.with(|tracker| tracker.borrow().active_list());
        for manager in managers {
            deliver_position(manager, position);
        }
    }

    fn fail_manager(manager: *const c_void, message: &str) {
        let Some(api) = load_api() else {
            return;
        };
        if let (Some(did_fail_with_message), Some(make_string), Ok(text)) = (
            api.did_fail_with_message,
            api.make_string,
            CString::new(message),
        ) {
            unsafe {
                let string = make_string(text.as_ptr());
                if !string.is_null() {
                    did_fail_with_message(manager, string);
                    (api.release)(string);
                    return;
                }
            }
        }
        unsafe {
            (api.did_fail)(manager);
        }
    }

    fn fail_all_active(message: &str) {
        let managers = TRACKER.with(|tracker| tracker.borrow().active_list());
        for manager in managers {
            fail_manager(manager, message);
        }
    }

    unsafe extern "C" fn on_start_updating(manager: *const c_void, _client_info: *const c_void) {
        if manager.is_null() {
            return;
        }
        let high_accuracy = TRACKER.with(|tracker| {
            let mut tracker = tracker.borrow_mut();
            tracker.start(manager);
            tracker.wants_high_accuracy()
        });
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(outcome) =
            TEST_SOURCE.with(|source| source.borrow().as_ref().map(|run| run(high_accuracy)))
        {
            match outcome {
                Ok(position) => deliver_position(manager, position),
                Err(message) => fail_manager(manager, &message),
            }
            return;
        }
        if background() {
            fail_manager(manager, "Location access is disabled in background mode.");
            return;
        }
        let enabled: Bool =
            unsafe { msg_send![class!(CLLocationManager), locationServicesEnabled] };
        if !enabled.as_bool() {
            fail_manager(manager, "Location Services are disabled.");
            return;
        }
        with_manager(|cl| unsafe {
            let status: i32 = msg_send![cl, authorizationStatus];
            if is_denied_status(status) {
                fail_manager(manager, "Location access is denied.");
                return;
            }
            let accuracy = accuracy_value(high_accuracy);
            let _: () = msg_send![cl, setDesiredAccuracy: accuracy];
            if status == 0 {
                let _: () = msg_send![cl, requestWhenInUseAuthorization];
            }
            let _: () = msg_send![cl, startUpdatingLocation];
        });
    }

    unsafe extern "C" fn on_stop_updating(manager: *const c_void, _client_info: *const c_void) {
        if manager.is_null() {
            return;
        }
        let (empty, high_accuracy) = TRACKER.with(|tracker| {
            let mut tracker = tracker.borrow_mut();
            let empty = tracker.stop(manager);
            (empty, tracker.wants_high_accuracy())
        });
        MANAGER.with(|cell| {
            let Some(cl) = cell.borrow().clone() else {
                return;
            };
            unsafe {
                if empty {
                    let _: () = msg_send![&*cl, stopUpdatingLocation];
                } else {
                    let accuracy = accuracy_value(high_accuracy);
                    let _: () = msg_send![&*cl, setDesiredAccuracy: accuracy];
                }
            }
        });
    }

    unsafe extern "C" fn on_set_high_accuracy(
        manager: *const c_void,
        enable: bool,
        _client_info: *const c_void,
    ) {
        if manager.is_null() {
            return;
        }
        let high_accuracy =
            TRACKER.with(|tracker| tracker.borrow_mut().set_high_accuracy(manager, enable));
        MANAGER.with(|cell| {
            let Some(cl) = cell.borrow().clone() else {
                return;
            };
            let accuracy = accuracy_value(high_accuracy);
            unsafe {
                let _: () = msg_send![&*cl, setDesiredAccuracy: accuracy];
            }
        });
    }

    pub fn attach(configuration: &WKWebViewConfiguration) {
        let Some(api) = load_api() else {
            return;
        };
        let pool: Option<Retained<AnyObject>> = unsafe { msg_send![configuration, processPool] };
        let Some(pool) = pool else {
            return;
        };
        let manager = unsafe { (api.get_manager)(Retained::as_ptr(&pool).cast::<c_void>()) };
        if manager.is_null() {
            return;
        }
        let fresh = ATTACHED.with(|attached| {
            let mut attached = attached.borrow_mut();
            if attached.contains(&manager) {
                false
            } else {
                attached.push(manager);
                true
            }
        });
        if fresh {
            unsafe {
                (api.set_provider)(manager, &PROVIDER.base);
            }
        }
    }

    pub fn drain_on_exit() {
        let _ = TRACKER.try_with(|tracker| tracker.borrow_mut().clear());
        let _ = MANAGER.try_with(|cell| {
            if let Some(cl) = cell.borrow_mut().take() {
                unsafe {
                    let _: () = msg_send![&*cl, stopUpdatingLocation];
                    let _: () = msg_send![&*cl, setDelegate: std::ptr::null::<AnyObject>()];
                }
            }
        });
        let _ = DELEGATE.try_with(|kept| {
            kept.borrow_mut().take();
        });
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn set_test_source(source: Option<TestSource>) {
        TEST_SOURCE.with(|slot| *slot.borrow_mut() = source);
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) use mac::{Coordinate2D, LocationDelegate};

#[cfg(all(target_os = "macos", any(test, feature = "test-hooks")))]
pub use mac::{TestSource, set_test_source};

#[cfg(target_os = "macos")]
pub use mac::{attach, drain_on_exit};

#[cfg(not(target_os = "macos"))]
pub fn drain_on_exit() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_conversion_filters_invalid_fields() {
        assert_eq!(
            position_from_sample(Sample {
                timestamp: 1000.0,
                latitude: 37.7749,
                longitude: -122.4194,
                horizontal_accuracy: -1.0,
                altitude: 10.0,
                vertical_accuracy: 5.0,
                course: 90.0,
                speed: 2.0,
            }),
            None
        );
        assert_eq!(
            position_from_sample(Sample {
                timestamp: 1000.0,
                latitude: f64::NAN,
                longitude: -122.4194,
                horizontal_accuracy: 5.0,
                altitude: 10.0,
                vertical_accuracy: 5.0,
                course: 90.0,
                speed: 2.0,
            }),
            None
        );
        let minimal = position_from_sample(Sample {
            timestamp: 1000.0,
            latitude: 37.7749,
            longitude: -122.4194,
            horizontal_accuracy: 15.0,
            altitude: 10.0,
            vertical_accuracy: -1.0,
            course: -1.0,
            speed: -1.0,
        })
        .unwrap();
        assert_eq!(
            minimal,
            Position {
                timestamp: 1000.0,
                latitude: 37.7749,
                longitude: -122.4194,
                accuracy: 15.0,
                altitude: None,
                altitude_accuracy: None,
                heading: None,
                speed: None,
            }
        );
        let full = position_from_sample(Sample {
            timestamp: 1000.0,
            latitude: 37.7749,
            longitude: -122.4194,
            horizontal_accuracy: 5.0,
            altitude: 42.0,
            vertical_accuracy: 3.0,
            course: 180.0,
            speed: 4.5,
        })
        .unwrap();
        assert_eq!(full.altitude, Some(42.0));
        assert_eq!(full.altitude_accuracy, Some(3.0));
        assert_eq!(full.heading, Some(180.0));
        assert_eq!(full.speed, Some(4.5));
    }

    #[test]
    fn authorization_and_transient_error_classification() {
        assert!(!is_denied_status(0));
        assert!(is_denied_status(1));
        assert!(is_denied_status(2));
        assert!(!is_denied_status(3));
        assert!(!is_denied_status(4));
        assert!(!is_authorized_status(0));
        assert!(!is_authorized_status(2));
        assert!(is_authorized_status(3));
        assert!(is_authorized_status(4));
        assert!(is_transient_location_error("kCLErrorDomain", 0));
        assert!(!is_transient_location_error("kCLErrorDomain", 1));
        assert!(!is_transient_location_error("OtherDomain", 0));
    }

    #[test]
    fn tracker_merges_active_and_high_accuracy_managers() {
        let mut tracker = Tracker::default();
        assert!(!tracker.is_active());
        tracker.start(1usize);
        tracker.start(1usize);
        assert_eq!(tracker.active_list(), vec![1usize]);
        assert!(tracker.set_high_accuracy(1usize, true));
        tracker.start(2usize);
        assert!(tracker.set_high_accuracy(2usize, false));
        assert!(!tracker.stop(1usize));
        assert!(!tracker.wants_high_accuracy());
        assert!(tracker.stop(2usize));
        assert!(!tracker.is_active());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn location_delegate_signatures_match_core_location() {
        use objc2::ClassType as _;
        crate::native_audit::assert_signatures(
            LocationDelegate::class(),
            &[
                ("locationManager:didUpdateLocations:", "v@:@@"),
                ("locationManager:didFailWithError:", "v@:@@"),
                ("locationManagerDidChangeAuthorization:", "v@:@"),
            ],
        );
    }
}
