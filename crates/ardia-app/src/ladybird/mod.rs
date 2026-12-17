#[cfg(target_os = "macos")]
pub mod hub;
#[cfg(target_os = "macos")]
pub mod mach_ipc;
pub mod page;
pub mod protocol;
pub mod runtime;
pub mod tabs;
#[cfg(target_os = "macos")]
pub mod view;

use std::sync::Arc;

use ardia_state::TabId;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LadybirdNavigation {
    pub url: String,
    pub committed_url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LadybirdEvent {
    Navigation(LadybirdNavigation),
    Committed { url: String },
    FramePresented,
    Zoom(f64),
    FindMatches(Option<u32>, u32),
    OpenUrl { url: String, background: bool },
    WindowClose,
    Crashed,
}

pub type LadybirdSink = Arc<dyn Fn(TabId, LadybirdEvent) + Send + Sync>;
