use std::sync::Arc;

use gpui::App;

use crate::coordinator::{AppCoordinator, ShellEffect};

pub fn install(cx: &mut App, coordinator: &Arc<AppCoordinator>) {
    #[cfg(target_os = "linux")]
    desktop::follow(Arc::downgrade(coordinator));
    let weak = Arc::downgrade(coordinator);
    observe(move || {
        if let Some(coordinator) = weak.upgrade() {
            coordinator.effect(ShellEffect::SystemContrast(increase_contrast()));
            coordinator.effect(ShellEffect::SystemReduceMotion(reduce_motion()));
        }
    });
    ardia_ui::look::set_system_increase_contrast(increase_contrast(), cx);
    cx.set_reduce_motion(reduce_motion());
}

#[cfg(target_os = "macos")]
fn increase_contrast() -> bool {
    use objc2::msg_send;
    use objc2_app_kit::NSWorkspace;
    let workspace = NSWorkspace::sharedWorkspace();
    unsafe { msg_send![&*workspace, accessibilityDisplayShouldIncreaseContrast] }
}

#[cfg(not(target_os = "macos"))]
fn increase_contrast() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn reduce_motion() -> bool {
    use objc2::msg_send;
    use objc2_app_kit::NSWorkspace;
    let workspace = NSWorkspace::sharedWorkspace();
    unsafe { msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] }
}

#[cfg(not(target_os = "macos"))]
fn reduce_motion() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn observe(changed: impl Fn() + 'static) {
    use crate::note_center::{Center, Queue, observe_forever};
    let block =
        block2::RcBlock::new(move |_: std::ptr::NonNull<objc2::runtime::AnyObject>| changed());
    observe_forever(
        Center::Workspace,
        "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification",
        Queue::Main,
        &block,
    );
}

#[cfg(not(target_os = "macos"))]
fn observe(_changed: impl Fn() + 'static) {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopAccess {
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DesktopReadings {
    pub contrast: Option<u32>,
    pub reduced_motion: Option<u32>,
    pub gnome_animations: Option<bool>,
    pub kde_animation_factor: Option<f64>,
}

pub fn desktop_access(readings: DesktopReadings) -> DesktopAccess {
    let reduce_motion = match readings.reduced_motion {
        Some(value) => value == 1,
        None => {
            readings.gnome_animations == Some(false)
                || readings
                    .kde_animation_factor
                    .is_some_and(|factor| factor <= 0.0)
        }
    };
    DesktopAccess {
        increase_contrast: readings.contrast == Some(1),
        reduce_motion,
    }
}

#[cfg(target_os = "linux")]
mod desktop {
    use std::sync::Weak;

    use ashpd::desktop::settings::Settings;
    use futures_lite::StreamExt;

    use super::{DesktopAccess, DesktopReadings, desktop_access};
    use crate::coordinator::{AppCoordinator, ShellEffect};

    const APPEARANCE: &str = "org.freedesktop.appearance";
    const GNOME_INTERFACE: &str = "org.gnome.desktop.interface";
    const KDE_GLOBALS: &str = "org.kde.kdeglobals.KDE";

    async fn read(settings: &Settings) -> DesktopReadings {
        DesktopReadings {
            contrast: settings.read::<u32>(APPEARANCE, "contrast").await.ok(),
            reduced_motion: settings
                .read::<u32>(APPEARANCE, "reduced-motion")
                .await
                .ok(),
            gnome_animations: settings
                .read::<bool>(GNOME_INTERFACE, "enable-animations")
                .await
                .ok(),
            kde_animation_factor: settings
                .read::<f64>(KDE_GLOBALS, "AnimationDurationFactor")
                .await
                .ok(),
        }
    }

    fn send(coordinator: &Weak<AppCoordinator>, access: DesktopAccess) -> bool {
        let Some(coordinator) = coordinator.upgrade() else {
            return false;
        };
        coordinator.effect(ShellEffect::SystemContrast(access.increase_contrast));
        coordinator.effect(ShellEffect::SystemReduceMotion(access.reduce_motion));
        true
    }

    async fn listen(coordinator: Weak<AppCoordinator>) -> ashpd::Result<()> {
        let settings = Settings::new().await?;
        let mut last = desktop_access(read(&settings).await);
        if !send(&coordinator, last) {
            return Ok(());
        }
        let mut changes = settings.receive_setting_changed().await?;
        while let Some(change) = changes.next().await {
            if ![APPEARANCE, GNOME_INTERFACE, KDE_GLOBALS].contains(&change.namespace()) {
                continue;
            }
            let access = desktop_access(read(&settings).await);
            if access != last {
                last = access;
                if !send(&coordinator, access) {
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn follow(coordinator: Weak<AppCoordinator>) {
        let started = crate::counted::thread_under(
            "desktop-accessibility",
            crate::counted::token(),
            move || {
                if let Err(problem) = async_io::block_on(listen(coordinator)) {
                    log::info!(
                        "the desktop's contrast and motion settings weren't read: {problem}"
                    );
                }
            },
        );
        if let Err(problem) = started {
            log::warn!("couldn't watch the desktop's contrast and motion settings: {problem}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DesktopAccess, DesktopReadings, desktop_access};

    #[test]
    fn follows_the_portals_own_reduced_motion_and_high_contrast() {
        let access = desktop_access(DesktopReadings {
            contrast: Some(1),
            reduced_motion: Some(1),
            gnome_animations: Some(true),
            ..DesktopReadings::default()
        });
        assert_eq!(
            access,
            DesktopAccess {
                increase_contrast: true,
                reduce_motion: true
            }
        );
    }

    #[test]
    fn the_portal_answer_wins_over_older_desktop_switches() {
        let access = desktop_access(DesktopReadings {
            reduced_motion: Some(0),
            gnome_animations: Some(false),
            kde_animation_factor: Some(0.0),
            ..DesktopReadings::default()
        });
        assert!(!access.reduce_motion);
    }

    #[test]
    fn older_gnome_and_kde_switches_still_turn_motion_down() {
        for readings in [
            DesktopReadings {
                gnome_animations: Some(false),
                ..DesktopReadings::default()
            },
            DesktopReadings {
                kde_animation_factor: Some(0.0),
                ..DesktopReadings::default()
            },
        ] {
            assert!(desktop_access(readings).reduce_motion, "{readings:?}");
        }
        assert!(
            !desktop_access(DesktopReadings {
                kde_animation_factor: Some(0.5),
                ..DesktopReadings::default()
            })
            .reduce_motion
        );
    }

    #[test]
    fn a_desktop_that_answers_nothing_keeps_full_motion_and_normal_contrast() {
        assert_eq!(
            desktop_access(DesktopReadings::default()),
            DesktopAccess::default()
        );
    }
}
