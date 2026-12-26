#[cfg(windows)]
#[path = "sparse_files/windows.rs"]
mod platform;
#[cfg(not(windows))]
#[path = "sparse_files/non_windows.rs"]
mod platform;

pub use platform::grow;
