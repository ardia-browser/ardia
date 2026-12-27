#[cfg(windows)]
#[path = "windows.rs"]
mod windows;
#[cfg(windows)]
pub use windows::seconds_since_input;

#[cfg(not(windows))]
pub fn seconds_since_input() -> f64 {
    0.0
}

pub fn observe() {}
