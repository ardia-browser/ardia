#[path = "background.rs"]
pub mod background;
use crate::platform::setup_driver as driver;

pub(crate) use driver::confirmed_default;
pub use driver::{PlatformSystem, desktop};
