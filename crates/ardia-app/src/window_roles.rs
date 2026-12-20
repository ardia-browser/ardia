use std::cell::RefCell;
use std::sync::Arc;

use ardia_engine::NativeWindowHandle;
use ardia_platform::HostWindowHandle;
pub use ardia_platform::WindowRole;
use ardia_state::WindowId;
use ardia_state::windows::WindowKind;
use ardia_ui::host::UtilityWindowKind;

use crate::AppCoordinator;

pub const STANDARD_SUBROLE: &str = "AXStandardWindow";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackedUtility {
    Window(UtilityWindowKind),
    Alert,
}

impl TrackedUtility {
    pub fn role(self) -> WindowRole {
        match self {
            TrackedUtility::Window(kind) => utility_role(kind),
            TrackedUtility::Alert => WindowRole::Dialog,
        }
    }

    pub fn keeps_on_top(self, kept_on_top: bool, floating_browser_open: bool) -> Option<bool> {
        match self {
            TrackedUtility::Window(kind) => {
                utility_keeps_on_top(kind, kept_on_top, floating_browser_open)
            }
            TrackedUtility::Alert => {
                let wanted = utility_layer(floating_browser_open) == WindowLayer::AboveOtherApps;
                (kept_on_top != wanted).then_some(wanted)
            }
        }
    }

    pub fn level(self, current: isize, floating_browser_open: bool) -> Option<isize> {
        match self {
            TrackedUtility::Window(kind) => utility_level(kind, current, floating_browser_open),
            TrackedUtility::Alert => {
                if current > FLOATING_LEVEL {
                    return None;
                }
                let wanted = utility_layer(floating_browser_open).level();
                (current != wanted).then_some(wanted)
            }
        }
    }
}

pub fn utility_role(kind: UtilityWindowKind) -> WindowRole {
    match kind {
        UtilityWindowKind::Settings
        | UtilityWindowKind::Import
        | UtilityWindowKind::Onboarding
        | UtilityWindowKind::Intro => WindowRole::Dialog,
        UtilityWindowKind::PluginInspector => WindowRole::Floating,
    }
}

pub fn browser_role(kind: WindowKind) -> Option<WindowRole> {
    (kind == WindowKind::LittleArdia).then_some(WindowRole::Floating)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowLayer {
    Normal,
    AboveOtherApps,
}

pub const NORMAL_LEVEL: isize = 0;
pub const FLOATING_LEVEL: isize = 3;

impl WindowLayer {
    pub const fn level(self) -> isize {
        match self {
            WindowLayer::Normal => NORMAL_LEVEL,
            WindowLayer::AboveOtherApps => FLOATING_LEVEL,
        }
    }
}

pub fn browser_layer(kind: WindowKind, little_ardia_stays_on_top: bool) -> WindowLayer {
    if kind == WindowKind::LittleArdia && little_ardia_stays_on_top {
        WindowLayer::AboveOtherApps
    } else {
        WindowLayer::Normal
    }
}

pub fn utility_layer(floating_window_open: bool) -> WindowLayer {
    if floating_window_open {
        WindowLayer::AboveOtherApps
    } else {
        WindowLayer::Normal
    }
}

pub fn utility_keeps_on_top(
    kind: UtilityWindowKind,
    kept_on_top: bool,
    floating_browser_open: bool,
) -> Option<bool> {
    if kind == UtilityWindowKind::Intro {
        return None;
    }
    let wanted = utility_layer(floating_browser_open) == WindowLayer::AboveOtherApps;
    (kept_on_top != wanted).then_some(wanted)
}

pub fn utility_level(
    kind: UtilityWindowKind,
    current: isize,
    floating_browser_open: bool,
) -> Option<isize> {
    if kind == UtilityWindowKind::Intro || current > FLOATING_LEVEL {
        return None;
    }
    let wanted = utility_layer(floating_browser_open).level();
    (current != wanted).then_some(wanted)
}

fn settle_utility_level(window: &mut gpui::Window, kind: TrackedUtility, floating: bool) {
    crate::host_window::settle_utility_level(window, kind, floating);
}

thread_local! {
    static UTILITIES: RefCell<Vec<(gpui::AnyWindowHandle, TrackedUtility)>> =
        const { RefCell::new(Vec::new()) };
}

fn little_ardia_opens_on_top(
    coordinator: &AppCoordinator,
    window: &WindowId,
    cx: &mut gpui::App,
) -> bool {
    let extension_popup = coordinator.take_opening_extension_popup(window);
    coordinator
        .store()
        .snapshot()
        .settings
        .little_ardia_stays_on_top
        || (extension_popup && floating_browser_open(coordinator, cx))
}

fn resolve_owner_handle(
    coordinator: &AppCoordinator,
    popup: gpui::AnyWindowHandle,
    owner: &WindowId,
    cx: &mut gpui::App,
) -> Option<HostWindowHandle> {
    coordinator
        .gpui_window(owner)
        .filter(|&owner_handle| owner_handle != popup)
        .and_then(|owner_handle| {
            owner_handle
                .update(cx, |_, native_window, _| {
                    crate::host_window::window_owner_handle(native_window)
                })
                .ok()
                .flatten()
        })
}

pub fn apply_popup_owner(
    coordinator: &AppCoordinator,
    popup: &WindowId,
    owner: &WindowId,
    cx: &mut gpui::App,
) -> bool {
    if coordinator.popup_opener(popup).as_ref() != Some(owner) {
        return false;
    }
    let Some(popup_handle) = coordinator.gpui_window(popup) else {
        return false;
    };
    let Some(owner_handle) = resolve_owner_handle(coordinator, popup_handle, owner, cx) else {
        return false;
    };
    popup_handle
        .update(cx, |_, native_window, _| {
            crate::host_window::set_window_owner(native_window, owner_handle)
        })
        .unwrap_or(false)
}

pub fn mark_browser_window(
    coordinator: &AppCoordinator,
    handle: gpui::AnyWindowHandle,
    window: &WindowId,
    kind: WindowKind,
    cx: &mut gpui::App,
) {
    let owner = coordinator
        .popup_opener(window)
        .and_then(|opener| resolve_owner_handle(coordinator, handle, &opener, cx));
    let layer = browser_layer(kind, little_ardia_opens_on_top(coordinator, window, cx));
    let kept = handle
        .update(cx, |_, native_window, _| {
            if let Some(owner) = owner {
                let _ = crate::host_window::set_window_owner(native_window, owner);
            }
            if let Some(native) = crate::window_frames::utility_native(native_window) {
                describe_browser_window(native, kind);
            }
            layer == WindowLayer::AboveOtherApps
                && crate::host_window::keep_above_other_apps(native_window)
        })
        .unwrap_or(false);
    if kept {
        ardia_ui::sidebar::strip_drag::note_window_floating(window, true);
        settle_utilities(true, cx);
    }
}

pub fn forget_floating(window: Option<&WindowId>) {
    if let Some(window) = window {
        ardia_ui::sidebar::strip_drag::note_window_floating(window, false);
    }
}

fn track_utility(window: &mut gpui::Window, kind: TrackedUtility) {
    if let Some(native) = crate::window_frames::utility_native(window) {
        float_for_window_managers(native, kind.role());
    }
    let handle = window.window_handle();
    UTILITIES.with_borrow_mut(|utilities| {
        utilities.retain(|(known, _)| *known != handle);
        utilities.push((handle, kind));
    });
}

pub fn float_utility(window: &mut gpui::Window, kind: UtilityWindowKind) {
    track_utility(window, TrackedUtility::Window(kind));
}

pub fn float_alert(window: &mut gpui::Window) {
    track_utility(window, TrackedUtility::Alert);
}

pub fn install_alert_restacking(coordinator: &Arc<AppCoordinator>, cx: &mut gpui::App) {
    let weak = coordinator.weak();
    ardia_ui::alert::on_alert_opened(cx, move |handle, cx| {
        let _ = handle.update(cx, |_, window, _| float_alert(window));
        let weak = weak.clone();
        cx.defer(move |cx| {
            if let Some(coordinator) = weak.upgrade() {
                restack_utilities(&coordinator, cx);
            }
        });
    });
}

fn browser_windows(coordinator: &AppCoordinator) -> Vec<gpui::AnyWindowHandle> {
    coordinator.bridge.lock().gpui.values().copied().collect()
}

pub fn floating_browser_open(coordinator: &AppCoordinator, cx: &mut gpui::App) -> bool {
    browser_windows(coordinator).into_iter().any(|handle| {
        handle
            .update(cx, |_, window, _| {
                crate::host_window::floats_above_other_apps(window)
            })
            .unwrap_or(false)
    })
}

pub fn restack_utilities(coordinator: &AppCoordinator, cx: &mut gpui::App) {
    let floating = floating_browser_open(coordinator, cx);
    settle_utilities(floating, cx);
}

fn settle_utilities(floating: bool, cx: &mut gpui::App) {
    let open = cx.windows();
    let utilities = UTILITIES.with_borrow(Clone::clone);
    let mut settled = Vec::with_capacity(utilities.len());
    let mut closed = Vec::new();
    for (handle, kind) in utilities {
        if handle
            .update(cx, |_, window, _| {
                settle_utility_level(window, kind, floating)
            })
            .is_err()
        {
            if !open.contains(&handle) {
                closed.push(handle);
            }
        } else {
            settled.push(handle);
        }
    }
    let mut discovered = Vec::new();
    for handle in open {
        if handle.downcast::<ardia_ui::alert::AlertView>().is_some()
            && !settled.contains(&handle)
            && handle
                .update(cx, |_, window, _| {
                    if let Some(native) = crate::window_frames::utility_native(window) {
                        float_for_window_managers(native, TrackedUtility::Alert.role());
                    }
                    settle_utility_level(window, TrackedUtility::Alert, floating);
                })
                .is_ok()
        {
            discovered.push(handle);
        }
    }
    if !closed.is_empty() || !discovered.is_empty() {
        UTILITIES.with_borrow_mut(|utilities| {
            if !closed.is_empty() {
                utilities.retain(|(handle, _)| !closed.contains(handle));
            }
            for handle in discovered {
                utilities.retain(|(known, _)| *known != handle);
                utilities.push((handle, TrackedUtility::Alert));
            }
        });
    }
}

pub fn bring_app_forward(activate: bool, cx: &mut gpui::App) {
    if activate {
        cx.activate(true);
    }
}

pub fn float_for_window_managers(window: NativeWindowHandle, role: WindowRole) {
    if let Some(handle) = HostWindowHandle::from_ptr(window.0) {
        crate::host_window::set_window_role(handle, role);
    }
}

pub fn describe_browser_window(window: NativeWindowHandle, kind: WindowKind) {
    if let Some(handle) = HostWindowHandle::from_ptr(window.0) {
        crate::host_window::set_window_accessibility_title(handle);
        if let Some(role) = browser_role(kind) {
            crate::host_window::set_window_role(handle, role);
        }
    }
}

pub fn accessibility_title_of(window: NativeWindowHandle) -> Option<String> {
    HostWindowHandle::from_ptr(window.0).and_then(crate::host_window::accessibility_title)
}

pub fn subrole_of(window: NativeWindowHandle) -> Option<String> {
    HostWindowHandle::from_ptr(window.0).and_then(crate::host_window::accessibility_subrole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_import_onboarding_and_intro_float_as_dialogs() {
        for kind in [
            UtilityWindowKind::Settings,
            UtilityWindowKind::Import,
            UtilityWindowKind::Onboarding,
            UtilityWindowKind::Intro,
        ] {
            assert_eq!(utility_role(kind).subrole(), "AXDialog", "{kind:?}");
        }
    }

    #[test]
    fn little_ardia_floats_and_main_windows_keep_tiling() {
        assert_eq!(
            browser_role(WindowKind::LittleArdia).map(WindowRole::subrole),
            Some("AXFloatingWindow")
        );
        assert_eq!(browser_role(WindowKind::Main), None);
        assert_eq!(browser_role(WindowKind::Incognito), None);
    }

    #[test]
    fn floating_windows_answer_a_subrole_aerospace_tracks() {
        assert_eq!(
            utility_role(UtilityWindowKind::PluginInspector).subrole(),
            "AXFloatingWindow"
        );
        assert_ne!(WindowRole::Floating.subrole(), "AXSystemFloatingWindow");
    }

    #[test]
    fn little_ardia_stays_above_other_apps_and_browser_windows_stay_normal() {
        let floating = browser_layer(WindowKind::LittleArdia, true);
        assert_eq!(floating, WindowLayer::AboveOtherApps);
        assert_eq!(floating.level(), 3);
        assert_eq!(
            browser_layer(WindowKind::LittleArdia, false),
            WindowLayer::Normal
        );
        assert_eq!(browser_layer(WindowKind::Main, true), WindowLayer::Normal);
        assert_eq!(
            browser_layer(WindowKind::Incognito, true),
            WindowLayer::Normal
        );
        assert_eq!(WindowLayer::Normal.level(), 0);
    }

    #[test]
    fn utilities_keep_on_top_only_while_a_kept_on_top_browser_window_is_open() {
        for kind in [
            UtilityWindowKind::Settings,
            UtilityWindowKind::Import,
            UtilityWindowKind::Onboarding,
            UtilityWindowKind::PluginInspector,
        ] {
            assert_eq!(
                utility_keeps_on_top(kind, false, true),
                Some(true),
                "{kind:?}"
            );
            assert_eq!(utility_keeps_on_top(kind, true, true), None, "{kind:?}");
            assert_eq!(
                utility_keeps_on_top(kind, true, false),
                Some(false),
                "{kind:?}"
            );
            assert_eq!(utility_keeps_on_top(kind, false, false), None, "{kind:?}");
        }
        for kept in [true, false] {
            for floating in [true, false] {
                assert_eq!(
                    utility_keeps_on_top(UtilityWindowKind::Intro, kept, floating),
                    None
                );
            }
        }
    }

    #[test]
    fn utility_windows_open_above_a_floating_window_and_normal_otherwise() {
        assert_eq!(utility_layer(true), WindowLayer::AboveOtherApps);
        assert_eq!(utility_layer(false), WindowLayer::Normal);
    }

    #[test]
    fn utilities_rise_with_a_floating_browser_window_and_settle_back_once_it_goes() {
        for kind in [
            UtilityWindowKind::Settings,
            UtilityWindowKind::Import,
            UtilityWindowKind::Onboarding,
            UtilityWindowKind::PluginInspector,
        ] {
            assert_eq!(
                utility_level(kind, NORMAL_LEVEL, true),
                Some(FLOATING_LEVEL)
            );
            assert_eq!(utility_level(kind, FLOATING_LEVEL, true), None);
            assert_eq!(
                utility_level(kind, FLOATING_LEVEL, false),
                Some(NORMAL_LEVEL)
            );
            assert_eq!(utility_level(kind, NORMAL_LEVEL, false), None);
        }
    }

    #[test]
    fn alerts_rise_and_settle_like_other_liftable_utilities() {
        assert_eq!(TrackedUtility::Alert.role().subrole(), "AXDialog");
        assert_eq!(TrackedUtility::Alert.keeps_on_top(false, true), Some(true));
        assert_eq!(TrackedUtility::Alert.keeps_on_top(true, true), None);
        assert_eq!(TrackedUtility::Alert.keeps_on_top(true, false), Some(false));
        assert_eq!(TrackedUtility::Alert.keeps_on_top(false, false), None);
        assert_eq!(
            TrackedUtility::Alert.level(NORMAL_LEVEL, true),
            Some(FLOATING_LEVEL)
        );
        assert_eq!(TrackedUtility::Alert.level(FLOATING_LEVEL, true), None);
        assert_eq!(
            TrackedUtility::Alert.level(FLOATING_LEVEL, false),
            Some(NORMAL_LEVEL)
        );
        assert_eq!(TrackedUtility::Alert.level(NORMAL_LEVEL, false), None);
        assert_eq!(TrackedUtility::Alert.level(25, true), None);
        assert_eq!(TrackedUtility::Alert.level(25, false), None);
    }

    #[test]
    fn intro_and_any_utility_above_floating_keep_their_own_level() {
        for floating in [true, false] {
            assert_eq!(utility_level(UtilityWindowKind::Intro, 25, floating), None);
            assert_eq!(
                utility_level(UtilityWindowKind::Intro, NORMAL_LEVEL, floating),
                None
            );
            assert_eq!(
                utility_level(UtilityWindowKind::Settings, 25, floating),
                None
            );
        }
    }
}
