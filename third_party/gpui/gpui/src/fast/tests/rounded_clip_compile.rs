use std::time::Duration;

use rand::{Rng as _, SeedableRng as _, rngs::StdRng};

use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, ContentMask, Corners, HitboxId,
    LayerContent, LayerFrame, LayerKey, LiquidGlassRegion, LiquidGlassStyle, MonochromeSprite,
    NativeGlassSurface, NativeViewId, PaintNativeView, PolychromeSprite, Quad, Rgba, ScaledPixels,
    Scene, Shadow, SpriteAnimationId, TileCoord, TileId, TimedTransformation, TransformationMatrix,
    decode_layer_tile,
    fast::{
        rounded_clip::{ClipOperation, Shape, record},
        rounded_clip_scene::tests::REPLAYS_EVERY_OPERATION,
    },
    layer_tile_id, layer_tile_texture_id, point, px,
    scene::SpriteAnimation,
    size,
};

const LAYERS: u32 = 6;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Layer,
    Clip,
    Group,
}

fn close(scene: &mut Scene, open: Open) {
    match open {
        Open::Layer => scene.pop_layer(),
        Open::Clip => record(scene, ClipOperation::End),
        Open::Group => scene.pop_group(),
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(width), ScaledPixels(height)),
    }
}

fn mask() -> ContentMask<ScaledPixels> {
    ContentMask {
        bounds: rect(0., 0., 400., 400.),
    }
}

fn shape(bounds: Bounds<ScaledPixels>, radius: f32, forced: bool) -> Shape {
    let radius = size(ScaledPixels(radius), ScaledPixels(radius));
    Shape {
        bounds,
        radii: Corners {
            top_left: radius,
            top_right: radius,
            bottom_left: radius,
            bottom_right: radius,
        },
        force_with_effects: forced,
    }
}

fn glyph(bounds: Bounds<ScaledPixels>, tile: u32) -> MonochromeSprite {
    MonochromeSprite {
        order: 0,
        bounds,
        content_mask: mask(),
        color: Default::default(),
        tile: AtlasTile {
            texture_id: AtlasTextureId {
                index: tile % 2,
                kind: AtlasTextureKind::Monochrome,
            },
            tile_id: TileId(tile),
            padding: 0,
            bounds: Default::default(),
        },
        transformation: TransformationMatrix::unit(),
        animation: SpriteAnimationId::NONE,
    }
}

fn layer_tile(key: u32, bounds: Bounds<ScaledPixels>) -> PolychromeSprite {
    PolychromeSprite {
        order: 0,
        pad: 0,
        grayscale: false.into(),
        opacity: 1.,
        bounds,
        content_mask: mask(),
        corner_radii: Default::default(),
        tile: AtlasTile {
            texture_id: layer_tile_texture_id(LayerKey(key)),
            tile_id: layer_tile_id(TileCoord { x: 0, y: 0 }),
            padding: 0,
            bounds: Default::default(),
        },
    }
}

fn add_layers(scene: &mut Scene) {
    for key in 0..LAYERS {
        scene.layers.frames.push(LayerFrame {
            key: LayerKey(key),
            generation: 1,
            background: Rgba::default(),
            tile_size: 512,
            content: LayerContent::from(Scene::default()),
            dirty_tiles: vec![TileCoord { x: 0, y: 0 }],
        });
    }
}

fn paint(seed: u64) -> Scene {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut scene = Scene::default();
    let (effects, popups, animated) = (seed % 2 == 0, seed % 3 == 0, seed % 5 == 0);
    let mut opened = Vec::new();
    let mut hitbox = HitboxId::placeholder();
    add_layers(&mut scene);
    for step in 0..160u32 {
        let bounds = rect(
            rng.random_range(-20..380) as f32 + 0.5,
            rng.random_range(-20..380) as f32,
            rng.random_range(1..160) as f32,
            rng.random_range(1..60) as f32 + 0.25,
        );
        match rng.random_range(0..26) {
            0..5 => scene.insert_primitive(Quad {
                bounds,
                content_mask: mask(),
                ..Default::default()
            }),
            5..11 => {
                scene.push_layer(bounds);
                for index in 0..rng.random_range(0..6u32) {
                    let mut bounds = bounds;
                    bounds.origin.x += ScaledPixels(index as f32 * 9.);
                    let sprite = glyph(bounds, rng.random_range(0..12));
                    if animated && rng.random_ratio(1, 4) {
                        scene.insert_animated_sprite(
                            sprite,
                            SpriteAnimation::new(
                                TimedTransformation::new(Duration::from_secs(1)),
                                point(px(4.), px(4.)),
                                1.,
                            ),
                        );
                    } else {
                        scene.insert_primitive(sprite);
                    }
                }
                scene.pop_layer();
            }
            11..13 => scene.insert_primitive(layer_tile(rng.random_range(0..LAYERS), bounds)),
            13 => {
                scene.push_layer(bounds);
                opened.push(Open::Layer);
            }
            14..17 if !opened.contains(&Open::Group) => {
                let shape = shape(bounds, rng.random_range(1..12) as f32, rng.random());
                record(&mut scene, ClipOperation::Begin(shape));
                opened.push(Open::Clip);
            }
            17..21 => {
                if let Some(open) = opened.pop() {
                    close(&mut scene, open);
                }
            }
            21 if popups => {
                let index = scene.len();
                scene
                    .fast_popups
                    .operations
                    .switch_to(index, rng.random_range(0..3));
            }
            22 if effects => scene.insert_liquid_glass(LiquidGlassRegion {
                id: u64::from(step),
                order: 0,
                bounds,
                content_mask: mask().bounds,
                corner_radius: ScaledPixels(6.),
                style: LiquidGlassStyle::Regular,
                tint: None,
                alpha: 1.,
                group_id: None,
                triangle: None,
            }),
            23 if effects => {
                hitbox = hitbox.next();
                scene.insert_primitive(PaintNativeView::new(
                    NativeViewId::for_test(step.into()),
                    hitbox,
                    bounds,
                    mask(),
                    Default::default(),
                ));
            }
            24 if effects && seed % 4 == 0 => {
                scene.push_group(0.5);
                opened.push(Open::Group);
            }
            25 if effects && seed % 8 == 0 && scene.allows_glass_surface() => {
                scene.push_glass_surface(
                    NativeGlassSurface {
                        id: u64::from(step) + 1000,
                        bounds,
                        content_mask: mask().bounds,
                        corner_radius: ScaledPixels(6.),
                        style: LiquidGlassStyle::Regular,
                        tint: None,
                    },
                    1.,
                );
                opened.push(Open::Group);
            }
            _ => scene.insert_primitive(Shadow {
                order: 0,
                blur_radius: ScaledPixels(4.),
                bounds,
                corner_radii: Default::default(),
                content_mask: mask(),
                color: Default::default(),
                shape_bounds: bounds,
                shape_corner_radii: Default::default(),
                inset: false.into(),
                knockout: 0,
            }),
        }
    }
    while let Some(open) = opened.pop() {
        close(&mut scene, open);
    }
    scene
}

fn drawn(scene: &Scene, lines: &mut Vec<String>) {
    lines.extend(scene.describe());
    for sprite in &scene.monochrome_sprites {
        lines.push(format!("{:?} {:?}", sprite.tile, sprite.animation));
    }
    for sprite in &scene.polychrome_sprites {
        lines.push(format!("{:?} {:?}", sprite.tile, sprite.corner_radii));
    }
    lines.push(format!("{:?}", scene.animations));
    lines.push(format!("{:?}", scene.native_views));
    lines.push(format!("{:?}", scene.native_holes));
    lines.push(format!("{:?}", scene.liquid_glass_regions));
    for group in &scene.groups {
        lines.push(format!(
            "{} {:?} {}",
            group.order, group.bounds, group.alpha
        ));
        lines.push(format!("{:?} {:?}", group.surface, group.upper_key));
        drawn(&group.content.borrow(), lines);
    }
    for frame in &scene.layers.frames {
        lines.push(format!("{:?} {:?}", frame.key, frame.background));
        if frame.tile_size == 0
            && let Some(child) = frame.content.scene()
        {
            drawn(child, lines);
        }
    }
}

fn carried(scene: &Scene, clipped: bool, counted: &mut usize) {
    for frame in &scene.layers.frames {
        if frame.tile_size != 0 && clipped {
            *counted += 1;
            assert!(
                scene.polychrome_sprites.iter().any(|sprite| {
                    decode_layer_tile(sprite.tile.texture_id, sprite.tile.tile_id)
                        .is_some_and(|(key, _)| key == frame.key)
                }),
                "a clip carries a layer it does not composite"
            );
        }
        if let Some(child) = frame.content.scene() {
            carried(child, true, counted);
        }
    }
    for sprite in &scene.polychrome_sprites {
        if let Some((key, _)) = decode_layer_tile(sprite.tile.texture_id, sprite.tile.tile_id) {
            assert!(
                scene.layers.frames.iter().any(|frame| frame.key == key),
                "a scene composites a layer it does not carry"
            );
        }
    }
}

#[test]
fn replaying_layers_flat_draws_what_replaying_every_operation_does() {
    let mut compiled = 0;
    for seed in 0..600 {
        let [flat, general] = [false, true].map(|general| {
            REPLAYS_EVERY_OPERATION.set(general);
            let mut scene = paint(seed);
            scene.finish();
            REPLAYS_EVERY_OPERATION.set(false);
            let mut lines = Vec::new();
            drawn(&scene, &mut lines);
            compiled += usize::from(scene.fast_rounded_clip.compiled);
            lines
        });
        assert_eq!(flat, general, "seed {seed}");
    }
    assert!(compiled > 600, "{compiled} scenes compiled clips");
}

#[test]
fn clips_carry_only_the_scroll_layers_they_composite() {
    let mut counted = 0;
    for seed in 0..200 {
        let mut scene = paint(seed);
        scene.finish();
        carried(&scene, false, &mut counted);
    }
    assert!(counted > 0);

    let mut scene = Scene::default();
    add_layers(&mut scene);
    for clip in 0..40u32 {
        let bounds = rect(clip as f32 * 9., 0., 8., 40.);
        record(&mut scene, ClipOperation::Begin(shape(bounds, 2., false)));
        scene.insert_primitive(Quad {
            bounds,
            content_mask: mask(),
            ..Default::default()
        });
        if clip == 7 {
            scene.insert_primitive(layer_tile(3, bounds));
        }
        record(&mut scene, ClipOperation::End);
    }
    scene.finish();
    counted = 0;
    carried(&scene, false, &mut counted);
    assert_eq!(counted, 1, "forty clips composite one scroll layer once");
}
