#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use gpui_wgpu::wgpu;

#[path = "../../gpui_wgpu/src/fast/backend_selection.rs"]
mod backend_selection;

use backend_selection::{BackendAttempt, native_backend_attempts, try_native_backend_attempts};

#[test]
fn native_backend_attempts_try_hardware_vulkan_before_gl() {
    assert_eq!(
        native_backend_attempts(false),
        [
            BackendAttempt {
                backends: wgpu::Backends::VULKAN,
                reject_software: true,
            },
            BackendAttempt {
                backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
                reject_software: false,
            },
        ]
    );
    assert_eq!(
        native_backend_attempts(true),
        [
            BackendAttempt {
                backends: wgpu::Backends::VULKAN,
                reject_software: true,
            },
            BackendAttempt {
                backends: wgpu::Backends::GL,
                reject_software: true,
            },
        ]
    );
}

#[test]
fn try_native_backend_attempts_skips_gl_when_hardware_vulkan_succeeds() {
    let mut seen = Vec::new();
    let chosen = try_native_backend_attempts(false, |attempt| {
        seen.push(attempt);
        Ok::<_, &'static str>(attempt.backends)
    });
    assert_eq!(chosen, Ok(wgpu::Backends::VULKAN));
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].backends.contains(wgpu::Backends::GL));
}

#[test]
fn try_native_backend_attempts_falls_back_to_gl_when_hardware_vulkan_fails() {
    let mut seen = Vec::new();
    let chosen = try_native_backend_attempts(false, |attempt| {
        seen.push(attempt);
        if seen.len() == 1 {
            Err("no hardware vulkan")
        } else {
            Ok(attempt)
        }
    });
    assert_eq!(
        chosen,
        Ok(BackendAttempt {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
            reject_software: false,
        })
    );
    assert_eq!(seen.len(), 2);
}

#[test]
fn try_native_backend_attempts_falls_back_to_hardware_gl_on_recovery() {
    let mut seen = Vec::new();
    let chosen = try_native_backend_attempts(true, |attempt| {
        seen.push(attempt);
        if seen.len() == 1 {
            Err("no hardware vulkan")
        } else {
            Ok(attempt)
        }
    });
    assert_eq!(
        chosen,
        Ok(BackendAttempt {
            backends: wgpu::Backends::GL,
            reject_software: true,
        })
    );
    assert_eq!(seen.len(), 2);
}

#[test]
fn try_native_backend_attempts_propagates_fallback_error_when_both_passes_fail() {
    let mut calls = 0;
    let result = try_native_backend_attempts(false, |_| -> Result<(), &'static str> {
        calls += 1;
        if calls == 1 {
            Err("vulkan failed")
        } else {
            Err("gl fallback failed")
        }
    });
    assert_eq!(calls, 2);
    assert_eq!(result, Err("gl fallback failed"));
}
