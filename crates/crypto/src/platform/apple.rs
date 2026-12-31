use core::ffi::{c_int, c_void};

extern "C" {
    fn memset_s(destination: *mut c_void, capacity: usize, value: c_int, count: usize) -> c_int;
}

pub(super) fn erase(bytes: &mut [u8]) {
    if bytes.is_empty() {
        return;
    }
    let status = unsafe { memset_s(bytes.as_mut_ptr().cast(), bytes.len(), 0, bytes.len()) };
    if status != 0 {
        super::zero(bytes);
    }
}
