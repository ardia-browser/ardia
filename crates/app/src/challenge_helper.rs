#[cfg_attr(unix, path = "challenge_helper/unix.rs")]
#[cfg_attr(not(unix), path = "challenge_helper/unsupported.rs")]
mod helper;

pub use helper::ask;
