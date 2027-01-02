use engine::NativeWindowHandle;

pub fn target_for(
    _coordinator: &crate::coordinator::AppCoordinator,
    _excluding: &state::WindowId,
) -> crate::little_space::SpaceTarget<state::WindowId> {
    crate::little_space::SpaceTarget::None
}

pub fn retarget_or_cancel(_window: Option<NativeWindowHandle>) -> bool {
    false
}

pub(crate) fn switch_to_space(
    _little: NativeWindowHandle,
    _destination: Option<NativeWindowHandle>,
    _deferred: Option<crate::window_present::DeferredSpaceSwitch>,
) -> bool {
    false
}
