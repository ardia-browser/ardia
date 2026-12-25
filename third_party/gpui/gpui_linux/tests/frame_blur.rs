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

fn edges(top: f32, bottom: f32, opacity: f32) -> Scene {
    let mut scene = Scene::default();
    scene.insert_primitive(quad(0., 0., 24., 64., gpui::white().into()));
    scene.insert_primitive(quad(24., 0., 24., 64., gpui::black().into()));
    for (y, height, radius) in [(0., top, 4.), (64. - bottom, bottom, -4.)] {
        if height > 0. {
            scene.insert_primitive(quad(
                0.,
                y,
                48.,
                height,
                gpui::frame_blur(radius).opacity(opacity),
            ));
        }
    }
    scene
}

fn renderer() -> Option<WgpuHeadlessRenderer> {
    match WgpuHeadlessRenderer::new() {
        Ok(renderer) => Some(renderer),
        Err(error) => {
            assert!(
                std::env::var_os("CI").is_none()
                    || std::env::var_os("ARDIA_ALLOW_NO_GPU_TESTS").is_some(),
                "the frame blur pixel test needs a headless renderer in CI: {error:#}"
            );
            eprintln!("skipped: no wgpu adapter ({error:#})");
            None
        }
    }
}

#[test]
fn a_frame_blur_softens_only_the_active_edges() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let window = size(DevicePixels(48), DevicePixels(64));
    for (top, bottom) in [(16., 16.), (0., 16.), (16., 0.), (0., 0.)] {
        let mut scene = edges(top, bottom, 1.);
        scene.finish();
        let mut covered = edges(top, bottom, 1.);
        covered.insert_primitive(quad(20., 4., 8., 4., gpui::red().into()));
        covered.insert_primitive(quad(20., 17., 8., 2., gpui::red().into()));
        covered.finish();
        for _ in 0..2 {
            let mut render = |scene: &Scene| {
                renderer
                    .render_scene_to_image(scene, window)
                    .expect("the scene renders")
            };
            let (image, covered) = (render(&scene), render(&covered));
            for (y, blurred) in [(4, top > 0.), (32, false), (60, bottom > 0.)] {
                let left = image.get_pixel(23, y)[0];
                let right = image.get_pixel(24, y)[0];
                assert!(left > right, "y={y}: {left}, {right}");
                assert_eq!(left < 253 && right > 2, blurred, "y={y}: {left}, {right}");
                assert_eq!(image.get_pixel(2, y).0, [255, 255, 255, 255], "y={y}");
                assert_eq!(image.get_pixel(45, y).0, [0, 0, 0, 255], "y={y}");
            }
            for (x, y, pixel) in covered.enumerate_pixels() {
                let expected =
                    if (20..28).contains(&x) && ((4..8).contains(&y) || (17..19).contains(&y)) {
                        [255, 0, 0, 255]
                    } else {
                        image.get_pixel(x, y).0
                    };
                assert_eq!(pixel.0, expected, "a later rectangle bled to {x},{y}");
            }
        }
    }
}

#[test]
fn a_fading_frame_blur_mixes_with_the_sharp_frame() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let window = size(DevicePixels(48), DevicePixels(64));
    let [sharp, half, full] = [0., 0.5, 1.].map(|opacity| {
        let mut scene = edges(16., 16., opacity);
        scene.finish();
        renderer
            .render_scene_to_image(&scene, window)
            .expect("the scene renders")
    });
    assert_ne!(sharp, full);
    for (x, y, pixel) in half.enumerate_pixels() {
        let mixed = (u16::from(sharp.get_pixel(x, y)[0]) + u16::from(full.get_pixel(x, y)[0])) / 2;
        let shown = u16::from(pixel[0]);
        assert!(shown.abs_diff(mixed) <= 2, "{x},{y}: {shown}, not {mixed}");
        assert_eq!(pixel[3], 255);
    }
}
