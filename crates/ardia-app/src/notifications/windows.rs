use super::*;

#[path = "desktop.rs"]
mod desktop;
pub use desktop::*;

#[path = "../notifications_toast.rs"]
pub mod toast;

fn notifier(responder: Option<Responder>) -> toast::DesktopNotifications {
    toast::DesktopNotifications::answering(responder)
}
