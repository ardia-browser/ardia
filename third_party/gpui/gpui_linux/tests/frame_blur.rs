#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use gpui::{
    Background, Bounds, ContentMask, DevicePixels, PlatformHeadlessRenderer as _, Quad,
    ScaledPixels, Scene, point, size,
};
use gpui_wgpu::WgpuHeadlessRenderer;

fn quad(x: f32, y: f32, width: f32, height: f32, background: Background) -> Quad {
    let bounds = Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(width), ScaledPixels(height)),
    };
    Quad {
        bounds,
        content_mask: ContentMask { bounds },
        background,
        ..Default::default()
    }
}

#[test]
fn a_frame_blur_softens_only_the_active_edges() {
    let mut renderer = match WgpuHeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(error) => {
            assert!(
                std::env::var_os("CI").is_none()
                    || std::env::var_os("ARDIA_ALLOW_NO_GPU_TESTS").is_some(),
                "the frame blur pixel test needs a headless renderer in CI: {error:#}"
            );
            eprintln!("skipped: no wgpu adapter ({error:#})");
            return;
        }
    };
    let window = size(DevicePixels(48), DevicePixels(64));
    for (top, bottom) in [(16., 16.), (0., 16.), (16., 0.), (0., 0.)] {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(0., 0., 24., 64., gpui::white().into()));
        scene.insert_primitive(quad(24., 0., 24., 64., gpui::black().into()));
        for (y, height, radius) in [(0., top, 4.), (64. - bottom, bottom, -4.)] {
            if height > 0. {
                scene.insert_primitive(quad(0., y, 48., height, gpui::frame_blur(radius)));
            }
        }
        scene.insert_primitive(quad(20., 1., 8., 1., gpui::red().into()));
        scene.finish();
        for _ in 0..2 {
            let image = renderer
                .render_scene_to_image(&scene, window)
                .expect("the scene renders");
            for (y, blurred) in [(4, top > 0.), (32, false), (60, bottom > 0.)] {
                let left = image.get_pixel(23, y)[0];
                let right = image.get_pixel(24, y)[0];
                assert!(left > right, "y={y}: {left}, {right}");
                assert_eq!(left < 253 && right > 2, blurred, "y={y}: {left}, {right}");
                assert_eq!(image.get_pixel(2, y).0, [255, 255, 255, 255], "y={y}");
                assert_eq!(image.get_pixel(45, y).0, [0, 0, 0, 255], "y={y}");
            }
            assert_eq!(image.get_pixel(24, 1).0, [255, 0, 0, 255], "painted later");
        }
    }
}
