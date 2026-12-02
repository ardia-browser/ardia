use std::cell::RefCell;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;

thread_local! {
    static CACHED: RefCell<Option<(Option<String>, Retained<AnyObject>)>> = const { RefCell::new(None) };
}

static SUITE: OnceLock<RwLock<Option<String>>> = OnceLock::new();

fn suite_name(dir: &Path) -> String {
    let bundle: *mut AnyObject = unsafe { msg_send![class!(NSBundle), mainBundle] };
    let id: *mut NSString = unsafe { msg_send![bundle, bundleIdentifier] };
    let id = if id.is_null() {
        "dev.ardia.browser".into()
    } else {
        unsafe { (*id).to_string() }
    };
    dir.join("Preferences")
        .join(id)
        .to_string_lossy()
        .into_owned()
}

pub fn use_defaults_dir(dir: Option<&Path>) {
    let suite = dir.map(suite_name);
    *SUITE
        .get_or_init(Default::default)
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = suite;
}

#[cfg(test)]
thread_local! {
    static TEST_SUITE: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn use_test_defaults_dir(dir: Option<&Path>) {
    TEST_SUITE.with(|suite| *suite.borrow_mut() = dir.map(suite_name));
}

pub fn defaults() -> Option<Retained<AnyObject>> {
    let suite = SUITE
        .get_or_init(Default::default)
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    #[cfg(test)]
    let suite = TEST_SUITE.with(|test| test.borrow().clone()).or(suite);
    if let Some(cached) = CACHED.with(|cached| {
        cached
            .borrow()
            .as_ref()
            .filter(|(key, _)| key == &suite)
            .map(|(_, value)| value.clone())
    }) {
        return Some(cached);
    }
    let result = unsafe {
        match suite.as_ref() {
            Some(suite) => {
                let name = NSString::from_str(suite);
                let alloc: *mut AnyObject = msg_send![class!(NSUserDefaults), alloc];
                let made: *mut AnyObject = msg_send![alloc, initWithSuiteName: &*name];
                Retained::from_raw(made)
            }
            None => msg_send![class!(NSUserDefaults), standardUserDefaults],
        }
    }?;
    CACHED.with(|cached| *cached.borrow_mut() = Some((suite.clone(), result.clone())));
    Some(result)
}
