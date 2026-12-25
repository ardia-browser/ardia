use std::os::fd::{AsFd as _, OwnedFd};

use gpui::{Corners, Pixels, Size, Tiling};
use gpui_util::ResultExt as _;
use wayland_client::{
    Proxy as _, QueueHandle,
    protocol::{wl_buffer, wl_compositor, wl_shm, wl_subcompositor, wl_subsurface, wl_surface},
};
use wayland_protocols::{
    wp::viewporter::client::{wp_viewport, wp_viewporter},
    xdg::shell::client::xdg_toplevel,
};

use crate::linux::WaylandClientStatePtr;

const GRID: i32 = 8;
const MARGIN: i32 = 3 * GRID;
const CORNER: i32 = 5 * GRID;
const TILE: i32 = MARGIN + CORNER;
const MIDDLE: i32 = GRID;
const SIDE: i32 = 2 * TILE + MIDDLE;
const PIECES: usize = 8;
const IMAGES_KEPT: usize = 4;
const HAIRLINE: f32 = 0.05;

struct Layer {
    sigma: f32,
    spread: f32,
    alpha: f32,
}

const FOCUSED: &[Layer] = &[
    Layer {
        sigma: 7.,
        spread: 5.,
        alpha: 0.15,
    },
    Layer {
        sigma: 2.5,
        spread: 2.,
        alpha: 0.10,
    },
];
const UNFOCUSED: &[Layer] = &[Layer {
    sigma: 5.,
    spread: 5.,
    alpha: 0.08,
}];

#[derive(Clone)]
pub(crate) struct ShadowGlobals {
    pub(crate) compositor: wl_compositor::WlCompositor,
    pub(crate) subcompositor: wl_subcompositor::WlSubcompositor,
    pub(crate) viewporter: wp_viewporter::WpViewporter,
    pub(crate) shm: wl_shm::WlShm,
    pub(crate) shm_file: fn(&[u8]) -> anyhow::Result<OwnedFd>,
    pub(crate) qh: QueueHandle<WaylandClientStatePtr>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowFrame {
    pub(crate) wanted: bool,
    pub(crate) draws_own_frame: bool,
    pub(crate) fills_screen: bool,
    pub(crate) tiling: Tiling,
    pub(crate) size: Size<Pixels>,
    pub(crate) radii: Corners<Pixels>,
    pub(crate) scale: f32,
    pub(crate) focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Image {
    pixels_per_grid: i32,
    radius: f32,
    focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    image: Image,
    pieces: [Option<Piece>; PIECES],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    position: (i32, i32),
    size: (i32, i32),
    source: (i32, i32, i32, i32),
}

impl Image {
    fn pixels(&self, points: i32) -> i32 {
        points / GRID * self.pixels_per_grid
    }
}

impl ShadowFrame {
    fn shown(&self) -> Option<Shown> {
        let (width, height) = (
            f32::from(self.size.width) as i32,
            f32::from(self.size.height) as i32,
        );
        if !self.wanted
            || !self.draws_own_frame
            || self.fills_screen
            || width < 2 * CORNER
            || height < 2 * CORNER
        {
            return None;
        }
        let radii = &self.radii;
        let radius = [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ]
        .into_iter()
        .map(f32::from)
        .fold(0., f32::max);
        Some(Shown {
            image: Image {
                pixels_per_grid: (GRID as f32 * self.scale).round().max(1.) as i32,
                radius: radius.min((CORNER / 2) as f32),
                focused: self.focused,
            },
            pieces: pieces(width, height, self.tiling),
        })
    }
}

pub(crate) fn is_activated(states: &[u8]) -> bool {
    let activated = u32::from(xdg_toplevel::State::Activated).to_ne_bytes();
    states.as_chunks::<4>().0.contains(&activated)
}

fn pieces(width: i32, height: i32, tiling: Tiling) -> [Option<Piece>; PIECES] {
    let far = SIDE - TILE;
    let corner = |tiled: bool, x: i32, y: i32, from_x: i32, from_y: i32| {
        (!tiled).then_some(Piece {
            position: (x, y),
            size: (TILE, TILE),
            source: (from_x, from_y, TILE, TILE),
        })
    };
    let (right, bottom) = (width - CORNER, height - CORNER);
    let span = |starts_tiled: bool, ends_tiled: bool, length: i32| {
        let start = if starts_tiled { 0 } else { CORNER };
        let end = if ends_tiled { length } else { length - CORNER };
        (start, end - start)
    };
    let (x, across) = span(tiling.left, tiling.right, width);
    let (y, down) = span(tiling.top, tiling.bottom, height);
    let edge = |tiled: bool, position, size: (i32, i32), source| {
        (!tiled && size.0 > 0 && size.1 > 0).then_some(Piece {
            position,
            size,
            source,
        })
    };
    [
        corner(tiling.top || tiling.left, -MARGIN, -MARGIN, 0, 0),
        corner(tiling.top || tiling.right, right, -MARGIN, far, 0),
        corner(tiling.bottom || tiling.right, right, bottom, far, far),
        corner(tiling.bottom || tiling.left, -MARGIN, bottom, 0, far),
        edge(
            tiling.top,
            (x, -MARGIN),
            (across, MARGIN),
            (TILE, 0, MIDDLE, MARGIN),
        ),
        edge(
            tiling.bottom,
            (x, height),
            (across, MARGIN),
            (TILE, SIDE - MARGIN, MIDDLE, MARGIN),
        ),
        edge(
            tiling.left,
            (-MARGIN, y),
            (MARGIN, down),
            (0, TILE, MARGIN, MIDDLE),
        ),
        edge(
            tiling.right,
            (width, y),
            (MARGIN, down),
            (SIDE - MARGIN, TILE, MARGIN, MIDDLE),
        ),
    ]
}

fn normal_cdf(x: f32) -> f32 {
    let z = x.abs() / std::f32::consts::SQRT_2;
    let t = 1. / (1. + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erf = 1. - poly * (-z * z).exp();
    0.5 * (1. + erf.copysign(x))
}

fn blurred_corner(x: f32, y: f32, sigma: f32, radius: f32) -> f32 {
    const STEPS: usize = 12;
    let from = (y - 3. * sigma).max(0.);
    let to = y + 3. * sigma;
    if to <= from {
        return 0.;
    }
    let step = (to - from) / STEPS as f32;
    let scale = step / (sigma * (2. * std::f32::consts::PI).sqrt());
    (0..STEPS)
        .map(|n| {
            let row = from + (n as f32 + 0.5) * step;
            let above = (radius - row).max(0.);
            let start = radius - (radius * radius - above * above).max(0.).sqrt();
            let away = (row - y) / sigma;
            scale * (-0.5 * away * away).exp() * normal_cdf((x - start) / sigma)
        })
        .sum()
}

fn distance_outside(x: f32, y: f32, radius: f32) -> f32 {
    let (across, down) = (radius - x, radius - y);
    if across > 0. && down > 0. {
        across.hypot(down) - radius
    } else {
        (-x).max(-y)
    }
}

fn shadow_alpha(x: f32, y: f32, image: &Image, pixels_per_point: f32) -> f32 {
    let covered = |by: f32| {
        let distance = distance_outside(x + by, y + by, image.radius + by);
        (0.5 - distance * pixels_per_point).clamp(0., 1.)
    };
    let window = covered(0.);
    if window >= 1. {
        return 0.;
    }
    let layers = if image.focused { FOCUSED } else { UNFOCUSED };
    let clear = layers
        .iter()
        .map(|layer| {
            let (x, y) = (x + layer.spread, y + layer.spread);
            1. - layer.alpha * blurred_corner(x, y, layer.sigma, image.radius + layer.spread)
        })
        .product::<f32>()
        * (1. - HAIRLINE * covered(1.));
    (1. - clear) * (1. - window)
}

fn draw(image: &Image) -> Vec<u8> {
    let side = image.pixels(SIDE) as usize;
    let pixels_per_point = image.pixels_per_grid as f32 / GRID as f32;
    let from_edge = |pixel: usize| (pixel as f32 + 0.5) / pixels_per_point - MARGIN as f32;
    let mut contents = vec![0; side * side * 4];
    for row in 0..side.div_ceil(2) {
        for column in 0..=row {
            let alpha = shadow_alpha(from_edge(column), from_edge(row), image, pixels_per_point);
            let alpha = (alpha * 255.).round() as u8;
            for (x, y) in [(column, row), (row, column)] {
                for (x, y) in [
                    (x, y),
                    (side - 1 - x, y),
                    (x, side - 1 - y),
                    (side - 1 - x, side - 1 - y),
                ] {
                    contents[(y * side + x) * 4 + 3] = alpha;
                }
            }
        }
    }
    contents
}

struct ShadowSurface {
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    viewport: wp_viewport::WpViewport,
}

impl ShadowSurface {
    fn new(globals: &ShadowGlobals, window: &wl_surface::WlSurface) -> Self {
        let qh = &globals.qh;
        let surface = globals.compositor.create_surface(qh, ());
        let subsurface = globals
            .subcompositor
            .get_subsurface(&surface, window, qh, ());
        subsurface.set_sync();
        subsurface.place_below(window);
        let nowhere = globals.compositor.create_region(qh, ());
        surface.set_input_region(Some(&nowhere));
        nowhere.destroy();
        Self {
            viewport: globals.viewporter.get_viewport(&surface, qh, ()),
            surface,
            subsurface,
        }
    }

    fn show(&self, piece: Option<(Image, Piece)>, buffer: Option<&wl_buffer::WlBuffer>) {
        if let (Some((image, piece)), Some(buffer)) = (piece, buffer) {
            let (x, y, width, height) = piece.source;
            let [x, y, width, height] =
                [x, y, width, height].map(|points| f64::from(image.pixels(points)));
            self.viewport.set_source(x, y, width, height);
            self.viewport.set_destination(piece.size.0, piece.size.1);
            self.subsurface
                .set_position(piece.position.0, piece.position.1);
            self.surface.attach(Some(buffer), 0, 0);
            if self.surface.version() >= wl_surface::REQ_DAMAGE_BUFFER_SINCE {
                self.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            } else {
                self.surface.damage(0, 0, i32::MAX, i32::MAX);
            }
        } else {
            self.surface.attach(None, 0, 0);
        }
        self.surface.commit();
    }

    fn destroy(&self) {
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

#[derive(Default)]
pub(crate) struct WindowShadow {
    pub(crate) wanted: bool,
    pub(crate) activated: bool,
    surfaces: Vec<ShadowSurface>,
    images: Vec<(Image, wl_buffer::WlBuffer)>,
    shown: Option<Shown>,
}

impl WindowShadow {
    pub(crate) fn sync(
        &mut self,
        globals: Option<ShadowGlobals>,
        window: &wl_surface::WlSurface,
        frame: ShadowFrame,
    ) {
        let shown = frame.shown();
        let Some(globals) = globals.filter(|_| shown != self.shown) else {
            return;
        };
        let buffer = shown.and_then(|shown| self.buffer(&globals, shown.image));
        let shown = shown.filter(|_| buffer.is_some());
        if self.surfaces.is_empty() && shown.is_some() {
            self.surfaces = (0..PIECES)
                .map(|_| ShadowSurface::new(&globals, window))
                .collect();
        }
        for (index, surface) in self.surfaces.iter().enumerate() {
            let piece = |shown: Option<Shown>| {
                shown.and_then(|shown| shown.pieces[index].map(|piece| (shown.image, piece)))
            };
            let next = piece(shown);
            if next != piece(self.shown) {
                surface.show(next, buffer.as_ref());
            }
        }
        self.shown = shown;
    }

    fn buffer(&mut self, globals: &ShadowGlobals, image: Image) -> Option<wl_buffer::WlBuffer> {
        if let Some(index) = self.images.iter().position(|(drawn, _)| *drawn == image) {
            let kept = self.images.remove(index);
            self.images.push(kept);
            return self.images.last().map(|(_, buffer)| buffer.clone());
        }
        let contents = draw(&image);
        let file = (globals.shm_file)(&contents).log_err()?;
        let qh = &globals.qh;
        let pool = globals
            .shm
            .create_pool(file.as_fd(), contents.len() as i32, qh, ());
        let format = wl_shm::Format::Argb8888;
        let side = image.pixels(SIDE);
        let buffer = pool.create_buffer(0, side, side, side * 4, format, qh, ());
        pool.destroy();
        if self.images.len() == IMAGES_KEPT {
            self.images.remove(0).1.destroy();
        }
        self.images.push((image, buffer.clone()));
        Some(buffer)
    }

    pub(crate) fn destroy(&mut self) {
        for surface in self.surfaces.drain(..) {
            surface.destroy();
        }
        for (_, buffer) in self.images.drain(..) {
            buffer.destroy();
        }
        self.shown = None;
    }
}

#[cfg(test)]
#[path = "window_shadow_tests.rs"]
mod tests;
