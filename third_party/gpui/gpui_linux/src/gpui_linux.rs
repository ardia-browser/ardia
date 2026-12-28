#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod fast;
mod linux;

pub use fast::x11_keyboard_loss::x11_popup_lost_keyboard_since;
pub use linux::{
    ATTACHED_NEEDS_X11, FdInterest, HostLoop, HostWatch, HostWaylandDisplay, NativeViewFrame,
    NativeViewNotice, attached_linux_platform, current_platform, linux_platform,
    settle_native_view_notices,
};
#[cfg(feature = "wayland")]
pub use linux::{WaylandShellSurfaces, wayland_shell_surfaces};

#[cfg(any(feature = "wayland", feature = "x11"))]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Default)]
enum WindowEffects {
    #[default]
    Headless,
    #[cfg(feature = "wayland")]
    Wayland { blur: Arc<AtomicBool> },
    #[cfg(feature = "x11")]
    X11 {
        alpha: bool,
        compositor: Arc<AtomicBool>,
    },
}

impl WindowEffects {
    fn capabilities(&self) -> (bool, bool) {
        match self {
            Self::Headless => (false, false),
            #[cfg(feature = "wayland")]
            Self::Wayland { blur } => (true, blur.load(Ordering::Relaxed)),
            #[cfg(feature = "x11")]
            Self::X11 { alpha, compositor } => {
                (*alpha && compositor.load(Ordering::Relaxed), false)
            }
        }
    }
}

static WINDOW_EFFECTS: parking_lot::Mutex<WindowEffects> =
    parking_lot::Mutex::new(WindowEffects::Headless);

pub fn window_effects() -> (bool, bool) {
    WINDOW_EFFECTS.lock().capabilities()
}

#[cfg(all(test, feature = "x11", feature = "wayland"))]
#[test]
fn window_effects_follow_only_the_installed_display() {
    for alpha in [false, true] {
        let compositor = Arc::new(AtomicBool::new(false));
        let x11 = WindowEffects::X11 {
            alpha,
            compositor: compositor.clone(),
        };
        let blur = Arc::new(AtomicBool::new(true));
        let wayland = WindowEffects::Wayland { blur: blur.clone() };
        for display in [x11.clone(), wayland, x11, WindowEffects::Headless] {
            for present in [true, false, true] {
                compositor.store(present, Ordering::Relaxed);
                blur.store(!present, Ordering::Relaxed);
                assert_eq!(
                    display.capabilities(),
                    match display {
                        WindowEffects::X11 { .. } => (alpha && present, false),
                        WindowEffects::Wayland { .. } => (true, !present),
                        WindowEffects::Headless => (false, false),
                    }
                );
            }
        }
    }
}
