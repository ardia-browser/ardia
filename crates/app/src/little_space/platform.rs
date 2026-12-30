use engine::NativeWindowHandle;

pub fn target_for(
    _coordinator: &crate::coordinator::AppCoordinator,
    _excluding: &state::WindowId,
) -> crate::little_space::SpaceTarget<NativeWindowHandle> {
    crate::little_space::SpaceTarget::None
}

pub fn is_pending(_little: NativeWindowHandle) -> bool {
    false
}

pub fn switch_to_space(
    _little: NativeWindowHandle,
    _destination: Option<NativeWindowHandle>,
    _background: bool,
) -> bool {
    false
}
