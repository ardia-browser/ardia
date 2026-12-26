#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use std::borrow::Cow;

use gpui::{
    AtlasKey, Bounds, ContentMask, Corners, DevicePixels, ImageId, PlatformHeadlessRenderer as _,
    Point, PolychromeSprite, Quad, RenderImageParams, Rgba, ScaledPixels, Scene, Shadow, point,
    size,
};
use gpui_wgpu::WgpuHeadlessRenderer;

fn knocked_out_shadow_scene(shadowed: bool, knocked_out: bool) -> Scene {
    let canvas = Bounds {
        origin: point(ScaledPixels(0.), ScaledPixels(0.)),
        size: size(ScaledPixels(96.), ScaledPixels(80.)),
    };
    let element = Bounds {
        origin: point(ScaledPixels(24.), ScaledPixels(20.)),
        size: size(ScaledPixels(48.), ScaledPixels(36.)),
    };
    let offset = Point {
        x: ScaledPixels(0.),
        y: ScaledPixels(4.),
    };
    let shape_bounds = Bounds {
        origin: Point {
            x: element.origin.x + offset.x,
            y: element.origin.y + offset.y,
        },
        size: element.size,
    };
    let mut scene = Scene::default();
    scene.insert_primitive(Quad {
        bounds: canvas,
        content_mask: ContentMask { bounds: canvas },
        background: Rgba {
            r: 0.925,
            g: 0.85,
            b: 0.87,
            a: 1.,
        }
        .into(),
        ..Default::default()
    });
    if shadowed {
        let blur_radius = ScaledPixels(8.);
        scene.insert_primitive(Shadow {
            order: 0,
            blur_radius,
            bounds: shape_bounds.dilate(blur_radius * 3.),
            corner_radii: Corners::default(),
            content_mask: ContentMask { bounds: canvas },
            color: gpui::black().opacity(0.4),
            shape_bounds,
            shape_corner_radii: Corners::all(ScaledPixels(14.)),
            inset: false.into(),
            knockout: if knocked_out {
                Shadow::knockout_from_shape(offset)
            } else {
                0
            },
        });
    }
    scene.finish();
    scene
}

fn headless_renderer() -> Option<WgpuHeadlessRenderer> {
    match WgpuHeadlessRenderer::new() {
        Ok(renderer) => Some(renderer),
        Err(error) => {
            assert!(
                std::env::var_os("CI").is_none()
                    || std::env::var_os("ARDIA_ALLOW_NO_GPU_TESTS").is_some(),
                "wgpu pixel tests require a headless renderer in CI: {error:#}"
            );
            eprintln!("skipped: no wgpu adapter ({error:#})");
            None
        }
    }
}

#[test]
fn a_knocked_out_shadow_leaves_its_element_untouched_and_shades_only_outside() {
    assert_eq!(std::mem::size_of::<Shadow>(), 28 * 4);
    assert_eq!(std::mem::offset_of!(Shadow, knockout), 27 * 4);
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let window = size(DevicePixels(96), DevicePixels(80));
    let bare = renderer
        .render_scene_to_image(&knocked_out_shadow_scene(false, false), window)
        .expect("bare scene rendered");
    let full = renderer
        .render_scene_to_image(&knocked_out_shadow_scene(true, false), window)
        .expect("full shadow scene rendered");
    let knocked = renderer
        .render_scene_to_image(&knocked_out_shadow_scene(true, true), window)
        .expect("knocked out shadow scene rendered");
    let inside = [(48, 38), (30, 26), (66, 50), (25, 38), (48, 21), (28, 24)];
    for (x, y) in inside {
        assert_eq!(
            knocked.get_pixel(x, y),
            bare.get_pixel(x, y),
            "inside at {x},{y}"
        );
    }
    assert!(
        full.get_pixel(48, 38).0[0] < bare.get_pixel(48, 38).0[0],
        "without the knockout the shadow shows under the element"
    );
    for (x, y) in [(48, 60), (48, 64), (76, 40), (20, 40)] {
        assert_eq!(
            knocked.get_pixel(x, y),
            full.get_pixel(x, y),
            "outside at {x},{y}"
        );
        assert!(
            knocked.get_pixel(x, y).0[0] < bare.get_pixel(x, y).0[0],
            "the shadow still shows outside at {x},{y}"
        );
    }
    assert!(
        knocked.get_pixel(25, 21).0[0] < bare.get_pixel(25, 21).0[0],
        "the rounded corner outside its arc keeps the shadow"
    );
}

#[test]
fn every_wgsl_variant_validates_with_shadow_knockout_and_matches_shadow_word_layout() {
    use gpui_wgpu::wgpu::naga;
    assert_eq!(std::mem::size_of::<Shadow>(), 28 * 4);
    assert_eq!(std::mem::offset_of!(Shadow, knockout), 27 * 4);
    let base = include_str!("../../gpui_wgpu/src/shaders.wgsl");
    let storage = include_str!("../../gpui_wgpu/src/shaders_storage.wgsl");
    let webgl = include_str!("../../gpui_wgpu/src/shaders_webgl.wgsl");
    let subpixel = include_str!("../../gpui_wgpu/src/shaders_subpixel.wgsl");
    for (name, source, capabilities) in [
        (
            "storage",
            format!("{base}\n{storage}"),
            naga::valid::Capabilities::empty(),
        ),
        (
            "webgl",
            format!("{base}\n{webgl}"),
            naga::valid::Capabilities::empty(),
        ),
        (
            "subpixel-storage",
            format!("enable dual_source_blending;\n{base}\n{storage}\n{subpixel}"),
            naga::valid::Capabilities::DUAL_SOURCE_BLENDING,
        ),
        (
            "subpixel-webgl",
            format!("enable dual_source_blending;\n{base}\n{webgl}\n{subpixel}"),
            naga::valid::Capabilities::DUAL_SOURCE_BLENDING,
        ),
    ] {
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|err| panic!("{name} wgsl failed to parse: {err}"));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
            .validate(&module)
            .unwrap_or_else(|err| panic!("{name} wgsl failed validation: {err}"));
    }
}

const DRAWN_SIDE: i32 = 16;

fn drawn_row(
    renderer: &mut WgpuHeadlessRenderer,
    image: usize,
    side: i32,
    texel: fn(i32) -> [u8; 4],
) -> Vec<u8> {
    let texels = (0..side * side).map(|i| texel(i % side)).collect();
    drawn_rows(renderer, image, (side, side), texels, 0.).swap_remove(8)
}

fn drawn_rows(
    renderer: &mut WgpuHeadlessRenderer,
    image: usize,
    (width, height): (i32, i32),
    texels: Vec<[u8; 4]>,
    offset: f32,
) -> Vec<Vec<u8>> {
    let bytes = texels.concat();
    let tile = renderer
        .sprite_atlas()
        .get_or_insert_with(
            AtlasKey::Image(RenderImageParams {
                image_id: ImageId(image),
                frame_index: 0,
                half_float: false,
            }),
            &mut || {
                Ok(Some((
                    size(DevicePixels(width), DevicePixels(height)),
                    Cow::Borrowed(&bytes),
                )))
            },
        )
        .expect("image uploaded")
        .expect("image tile");
    let bounds = Bounds {
        origin: point(ScaledPixels(0.), ScaledPixels(0.)),
        size: size(
            ScaledPixels(DRAWN_SIDE as f32),
            ScaledPixels(DRAWN_SIDE as f32),
        ),
    };
    let sprite_bounds = Bounds {
        origin: point(ScaledPixels(offset), ScaledPixels(offset)),
        ..bounds
    };
    let mut scene = Scene::default();
    scene.insert_primitive(Quad {
        bounds,
        content_mask: ContentMask { bounds },
        background: gpui::white().into(),
        ..Default::default()
    });
    scene.insert_primitive(PolychromeSprite {
        order: 0,
        pad: 0,
        grayscale: false.into(),
        bounds: sprite_bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Corners::default(),
        tile,
        opacity: 1.,
    });
    scene.finish();
    let window = size(DevicePixels(DRAWN_SIDE), DevicePixels(DRAWN_SIDE));
    let shown = renderer
        .render_scene_to_image(&scene, window)
        .expect("image scene rendered");
    (0..DRAWN_SIDE as u32)
        .map(|y| {
            (0..DRAWN_SIDE as u32)
                .map(|x| shown.get_pixel(x, y).0[0])
                .collect()
        })
        .collect()
}

#[test]
fn an_image_shrunk_one_way_stays_smooth_where_it_is_stretched() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let [unshrunk, shrunk] = [(9_007, DRAWN_SIDE), (9_008, 64)].map(|(image, width)| {
        let texels = (0..width * 2)
            .map(|i| if i < width { [0, 0, 0, 255] } else { [255; 4] })
            .collect();
        let rows = drawn_rows(&mut renderer, image, (width, 2), texels, 0.);
        let between_texel_centers = &rows[4..12];
        between_texel_centers
            .iter()
            .map(|row| row[8])
            .collect::<Vec<u8>>()
    });
    assert!(
        unshrunk
            .iter()
            .zip(&shrunk)
            .all(|(a, b)| a.abs_diff(*b) <= 1),
        "unshrunk {unshrunk:?}, shrunk {shrunk:?}"
    );
}

#[test]
fn a_shrunk_image_averages_its_texels_instead_of_skipping_them() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    for (image, side) in [(9_001, 64), (9_002, 256)] {
        let row = drawn_row(&mut renderer, image, side, |x| {
            let level = if x % 4 == 0 { 255 } else { 0 };
            [level, level, level, 255]
        });
        assert!(
            row.iter().all(|level| (62..=66).contains(level)),
            "{side}px image: {row:?}"
        );
    }
}

#[test]
fn a_shrunk_image_takes_no_color_from_transparent_texels() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    for (image, side) in [
        (9_003, 48),
        (9_005, 64),
        (9_006, 80),
        (9_010, 512),
        (9_011, 1024),
    ] {
        let row = drawn_row(&mut renderer, image, side, |x| {
            if x % 2 == 0 { [255; 4] } else { [0; 4] }
        });
        assert!(
            row.iter().all(|level| *level >= 253),
            "{side}px image: {row:?}"
        );
    }
}

#[test]
fn an_image_drawn_at_its_own_size_keeps_its_texels() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let row = drawn_row(&mut renderer, 9_004, DRAWN_SIDE, |x| {
        let level = if x % 2 == 0 { 255 } else { 0 };
        [level, level, level, 255]
    });
    let expected: Vec<u8> = (0..DRAWN_SIDE)
        .map(|x| if x % 2 == 0 { 255 } else { 0 })
        .collect();
    assert_eq!(row, expected);
}

#[test]
fn a_shrunk_image_off_the_pixel_grid_takes_nothing_from_its_atlas_neighbors() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    for offset in [0.25, -0.25] {
        for image in 0..32 {
            let level = if image % 2 == 0 { 0 } else { 255 };
            let texels = vec![[level, level, level, 255]; 64 * 64];
            let rows = drawn_rows(&mut renderer, 9_100 + image, (64, 64), texels, offset);
            assert!(
                rows.iter().flatten().all(|shown| *shown == level),
                "image {image} at {offset}: {rows:?}"
            );
        }
    }
}

#[test]
fn an_image_shrunk_past_sixteen_times_still_averages_all_its_texels() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    for (image, side) in [(9_200, 384), (9_210, 512), (9_220, 1024), (9_230, 2048)] {
        for period in [2, 4] {
            let average = 255 / period;
            for offset in [0., 1. / 64., 0.25] {
                let texels = (0..side * side)
                    .map(|i| {
                        let level = if i % side % period == period - 1 {
                            255
                        } else {
                            0
                        };
                        [level, level, level, 255]
                    })
                    .collect();
                let image = image + period as usize;
                let row =
                    drawn_rows(&mut renderer, image, (side, side), texels, offset).swap_remove(8);
                assert!(
                    row[1..15]
                        .iter()
                        .all(|level| (i32::from(*level) - average).abs() <= 3),
                    "{side}px image, one white column in {period}, at {offset}: {row:?}"
                );
            }
        }
    }
}
