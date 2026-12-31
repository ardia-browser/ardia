use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, ContentMask, Corners, LayerContent,
    LayerFrame, LayerKey, LiquidGlassRegion, LiquidGlassStyle, MonochromeSprite, PolychromeSprite,
    Quad, Rgba, ScaledPixels, Scene, SpriteAnimationId, TileCoord, TileId, TransformationMatrix,
    fast::rounded_clip::{ClipOperation, Shape, record},
    layer_tile_id, layer_tile_texture_id, point, size,
};

const TILE: u32 = 512;

struct Case {
    name: &'static str,
    clips: usize,
    layers: usize,
    rows: usize,
    glyphs: usize,
    glass: bool,
}

const fn case(name: &'static str, [clips, layers, rows, glyphs]: [usize; 4], glass: bool) -> Case {
    Case {
        name,
        clips,
        layers,
        rows,
        glyphs,
        glass,
    }
}

const CASES: [Case; 7] = [
    case("glass browser window", [2, 1, 60, 24], true),
    case("glass window, long sidebar", [4, 3, 160, 32], true),
    case("one clip, no scroll layer", [1, 0, 60, 24], false),
    case("browser window", [8, 4, 60, 24], false),
    case("settings page", [24, 6, 80, 24], false),
    case("tab grid", [64, 12, 80, 24], false),
    case("stress", [128, 32, 80, 24], false),
];

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(width), ScaledPixels(height)),
    }
}

fn quad(bounds: Bounds<ScaledPixels>) -> Quad {
    Quad {
        bounds,
        content_mask: ContentMask {
            bounds: rect(0., 0., 2880., 1800.),
        },
        ..Default::default()
    }
}

fn text(scene: &mut Scene, x: f32, y: f32, glyphs: usize) {
    scene.push_layer(rect(x, y, glyphs as f32 * 14., 32.));
    for glyph in 0..glyphs {
        scene.insert_primitive(MonochromeSprite {
            order: 0,
            bounds: rect(x + glyph as f32 * 14., y, 12., 28.),
            content_mask: ContentMask {
                bounds: rect(0., 0., 2880., 1800.),
            },
            color: Default::default(),
            tile: AtlasTile {
                texture_id: AtlasTextureId {
                    index: 0,
                    kind: AtlasTextureKind::Monochrome,
                },
                tile_id: TileId((glyph * 7 % 40) as u32),
                padding: 0,
                bounds: Default::default(),
            },
            transformation: TransformationMatrix::unit(),
            animation: SpriteAnimationId::NONE,
        });
    }
    scene.pop_layer();
}

fn tile(scene: &mut Scene, layer: usize, bounds: Bounds<ScaledPixels>) {
    scene.insert_primitive(PolychromeSprite {
        order: 0,
        pad: 0,
        grayscale: false.into(),
        opacity: 1.,
        bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Default::default(),
        tile: AtlasTile {
            texture_id: layer_tile_texture_id(LayerKey(layer as u32)),
            tile_id: layer_tile_id(TileCoord { x: 0, y: 0 }),
            padding: 0,
            bounds: Default::default(),
        },
    });
}

fn paint(scene: &mut Scene, case: &Case, frame: usize, content: &LayerContent) {
    let scroll = (frame % 64) as f32;
    scene.insert_primitive(quad(rect(0., 0., 2880., 1800.)));
    if case.glass {
        scene.insert_liquid_glass(LiquidGlassRegion {
            id: 1,
            order: 0,
            bounds: rect(0., 0., 420., 1800.),
            content_mask: rect(0., 0., 420., 1800.),
            corner_radius: ScaledPixels(12.),
            style: LiquidGlassStyle::Regular,
            tint: None,
            alpha: 1.,
            group_id: None,
            triangle: None,
        });
    }
    for row in 0..case.rows {
        let y = row as f32 * 22.;
        scene.insert_primitive(quad(rect(8., y, 400., 20.)));
        text(scene, 16., y, case.glyphs);
    }
    for clip in 0..case.clips {
        let (x, y) = (
            440. + (clip % 8) as f32 * 300.,
            (clip / 8) as f32 * 110. + 8.,
        );
        let bounds = rect(x, y, 290., 100.);
        let radius = size(ScaledPixels(12.), ScaledPixels(12.));
        record(
            scene,
            ClipOperation::Begin(Shape {
                bounds,
                radii: Corners {
                    top_left: radius,
                    top_right: radius,
                    bottom_left: radius,
                    bottom_right: radius,
                },
                force_with_effects: case.glass,
            }),
        );
        scene.insert_primitive(quad(bounds));
        if case.layers > 0 {
            tile(scene, clip % case.layers, bounds);
        }
        for line in 0..3 {
            text(scene, x + 8., y + line as f32 * 30. - scroll, 16);
        }
        record(scene, ClipOperation::End);
    }
    for layer in 0..case.layers {
        let dirty_tiles = (0..24)
            .map(|index| TileCoord {
                x: index % 4,
                y: index / 4,
            })
            .collect();
        scene.layers.frames.push(LayerFrame {
            key: LayerKey(layer as u32),
            generation: frame as u64,
            background: Rgba::default(),
            tile_size: TILE,
            content: content.clone(),
            dirty_tiles,
        });
    }
}

fn measure(case: &Case, frames: usize) -> (Duration, Duration, usize) {
    let mut scene = Scene::default();
    let content = LayerContent::from(Scene::default());
    let mut compile = Duration::ZERO;
    let mut finish = Duration::ZERO;
    for frame in 0..frames + 64 {
        scene.clear();
        paint(&mut scene, case, frame, &content);
        let started = Instant::now();
        crate::fast::rounded_clip_scene::compile(&mut scene);
        let compiled = started.elapsed();
        scene.finish();
        let finished = started.elapsed();
        if frame >= 64 {
            compile += compiled;
            finish += finished;
        }
        black_box(&scene);
    }
    let copies = scene
        .layers
        .frames
        .iter()
        .filter(|frame| frame.tile_size == 0)
        .filter_map(|frame| frame.content.scene())
        .flat_map(|child| &child.layers.frames)
        .filter(|frame| frame.tile_size != 0)
        .count();
    (compile / frames as u32, finish / frames as u32, copies)
}

#[test]
#[ignore = "a benchmark"]
fn rounded_clip_bench() {
    println!(
        "{:<28}{:>8}{:>8}{:>14}{:>14}{:>10}",
        "case", "clips", "layers", "compile us", "finish us", "copies"
    );
    for case in &CASES {
        let mut runs: Vec<_> = (0..9).map(|_| measure(case, 400)).collect();
        runs.sort_by_key(|run| run.0);
        let (compile, finish, copies) = runs[4];
        println!(
            "{:<28}{:>8}{:>8}{:>14.2}{:>14.2}{:>10}   spread {:.2}..{:.2}",
            case.name,
            case.clips,
            case.layers,
            compile.as_secs_f64() * 1e6,
            finish.as_secs_f64() * 1e6,
            copies,
            runs[0].0.as_secs_f64() * 1e6,
            runs[8].0.as_secs_f64() * 1e6,
        );
    }
}
