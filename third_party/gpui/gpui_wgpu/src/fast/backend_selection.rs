#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BackendAttempt {
    pub(crate) backends: crate::wgpu::Backends,
    pub(crate) reject_software: bool,
}

pub(crate) fn native_backend_attempts(reject_software: bool) -> [BackendAttempt; 2] {
    [
        BackendAttempt {
            backends: crate::wgpu::Backends::VULKAN,
            reject_software: true,
        },
        BackendAttempt {
            backends: if reject_software {
                crate::wgpu::Backends::GL
            } else {
                crate::wgpu::Backends::VULKAN | crate::wgpu::Backends::GL
            },
            reject_software,
        },
    ]
}

pub(crate) fn try_native_backend_attempts<T, E>(
    reject_software: bool,
    mut try_attempt: impl FnMut(BackendAttempt) -> Result<T, E>,
) -> Result<T, E> {
    let attempts = native_backend_attempts(reject_software);
    match try_attempt(attempts[0]) {
        Ok(value) => Ok(value),
        Err(_) => try_attempt(attempts[1]),
    }
}
