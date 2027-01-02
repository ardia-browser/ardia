#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use gpui_wgpu::{
    CompositorGpuHint, WgpuContext, outranks_opengl,
    wgpu::{AdapterInfo, Backend, DeviceType},
};

const KINDS: [DeviceType; 5] = [
    DeviceType::DiscreteGpu,
    DeviceType::IntegratedGpu,
    DeviceType::Other,
    DeviceType::VirtualGpu,
    DeviceType::Cpu,
];

const OPENGL_KINDS: [DeviceType; 3] = [
    DeviceType::IntegratedGpu,
    DeviceType::Other,
    DeviceType::Cpu,
];

fn adapter(kind: DeviceType, backend: Backend, vendor: u32, device: u32) -> AdapterInfo {
    AdapterInfo {
        vendor,
        device,
        ..AdapterInfo::new(kind, backend)
    }
}

#[test]
fn an_early_gpu_is_always_the_one_the_full_search_tries_first() {
    let mut compared = 0;
    for vulkan_kind in KINDS.into_iter().filter(|kind| outranks_opengl(*kind)) {
        for opengl_kind in OPENGL_KINDS {
            for filter in [None, Some(1), Some(2)] {
                for hint in [None, Some((1, 1)), Some((1, 2)), Some((2, 1))] {
                    let hint = hint.map(|(vendor_id, device_id)| CompositorGpuHint {
                        vendor_id,
                        device_id,
                    });
                    let rank =
                        |info: AdapterInfo| WgpuContext::adapter_rank(&info, filter, hint.as_ref());
                    let vulkan = rank(adapter(vulkan_kind, Backend::Vulkan, 1, 1));
                    let opengl = rank(adapter(opengl_kind, Backend::Gl, 1, 0));
                    assert!(vulkan < opengl, "{vulkan_kind:?} {opengl_kind:?}");
                    compared += 1;
                }
            }
        }
    }
    assert_eq!(compared, 2 * 3 * 3 * 4);
}

#[test]
fn a_gpu_that_opengl_can_outrank_is_never_taken_early() {
    let opengl = adapter(DeviceType::IntegratedGpu, Backend::Gl, 1, 0);
    for kind in KINDS.into_iter().filter(|kind| !outranks_opengl(*kind)) {
        let vulkan = adapter(kind, Backend::Vulkan, 1, 1);
        assert!(
            WgpuContext::adapter_rank(&opengl, None, None)
                < WgpuContext::adapter_rank(&vulkan, None, None)
        );
    }
}
