use std::time::{Duration, Instant};

use crate::primitives::gradient_fill::gradient_fill;
use crate::scale::px;
use crate::sidebar::motion_clock;
use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::load_fill::*;

pub const BLEND_START: f32 = 0.5;
pub const BLEND_FULL: f32 = 0.85;
pub const SHEEN_PERIOD: Duration = Duration::from_millis(1600);
pub const SHEEN_PASS: f32 = 0.78;
pub const SHEEN_HALF: f32 = 130.0;
pub const SHEEN_STRENGTH: f32 = 0.7;
pub const SHEEN_LIFT: f32 = 0.3;
pub const SHEEN_SAMPLES: usize = 3;
pub const SHEEN_FRONT: f32 = 32.0;
pub const TINT_BANDS: usize = 24;
pub const SHEEN_BANDS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadColors {
    pub primary: Hsla,
    pub secondary: Hsla,
}

impl LoadColors {
    pub fn single(color: Hsla) -> Self {
        LoadColors {
            primary: color,
            secondary: color,
        }
    }

    pub fn map(self, f: impl Fn(Hsla) -> Hsla) -> Self {
        LoadColors {
            primary: f(self.primary),
            secondary: f(self.secondary),
        }
    }

    pub fn blends(&self) -> bool {
        let (a, b) = (
            gpui::Rgba::from(self.primary),
            gpui::Rgba::from(self.secondary),
        );
        (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() > 0.02
    }
}

pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (gpui::Rgba::from(from), gpui::Rgba::from(to));
    Hsla::from(gpui::Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    })
}

pub fn blend_at(filled: f32) -> f32 {
    BLEND_START + (BLEND_FULL - BLEND_START) * filled.clamp(0.0, 1.0)
}

pub fn blend_ramp(filled: f32, width: f32) -> Vec<Stop> {
    let body = (filled.clamp(0.0, 1.0) * width).max(0.0);
    if width <= 0.0 || body <= 0.0 {
        return vec![(0.0, 0.0), (1.0, 0.0)];
    }
    vec![
        (0.0, blend_at(filled)),
        ((body / width).min(1.0), 0.0),
        (1.0, 0.0),
    ]
}

pub fn sheen_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn sheen_phase(since: Instant, now: Instant) -> Option<f32> {
    let cycle = now.saturating_duration_since(since).as_secs_f32() / SHEEN_PERIOD.as_secs_f32();
    let pass = cycle.fract() / SHEEN_PASS;
    (pass < 1.0).then(|| sheen_ease(pass))
}

pub fn sheen_half(width: f32) -> f32 {
    SHEEN_HALF.min(width * 0.3).max(0.0)
}

pub fn sheen_band(phase: f32, filled: f32, width: f32) -> Vec<Stop> {
    let half = sheen_half(width);
    let body = filled.clamp(0.0, 1.0) * width;
    if width <= 0.0 || half <= 0.0 {
        return vec![(0.0, 0.0), (1.0, 0.0)];
    }
    let centre = -half + phase.clamp(0.0, 1.0) * (body + 2.0 * half);
    let samples = SHEEN_SAMPLES as f32;
    let raw: Vec<Stop> = (0..=2 * SHEEN_SAMPLES)
        .map(|i| {
            let offset = i as f32 / samples - 1.0;
            let x = centre + offset * half;
            let lit = sheen_ease(1.0 - (x - body) / SHEEN_FRONT);
            (x, sheen_ease(1.0 - offset.abs()) * lit)
        })
        .collect();
    std::iter::once(0.0)
        .chain(
            raw.iter()
                .map(|(x, _)| *x)
                .filter(|x| *x > 0.0 && *x < width),
        )
        .chain([width])
        .map(|x| (x / width, stop_at(&raw, x)))
        .collect()
}

pub fn banded(glow: &[Stop], height: f32, limit: usize) -> Vec<Stop> {
    let bands = (height.max(0.0) * 2.0)
        .ceil()
        .clamp(1.0, limit.max(1) as f32) as usize;
    (0..bands)
        .flat_map(|i| {
            let (top, bottom) = (i as f32 / bands as f32, (i + 1) as f32 / bands as f32);
            let alpha = stop_at(glow, 0.5 * (top + bottom));
            [(top, alpha), (bottom, alpha)]
        })
        .collect()
}

pub fn rim_radius(width: f32, height: f32, radius: f32) -> f32 {
    radius.max(0.0).min(width / 2.0).min(height / 2.0)
}

pub(super) fn drop_line(stops: &[Stop]) -> Vec<Stop> {
    stops[..stops.len().saturating_sub(2)].to_vec()
}

pub(super) fn fade_at(plate: &Plate, width: f32, travel: f32, x: f32) -> f32 {
    let plate_w = width + plate.extra;
    if plate_w <= 0.0 {
        return 0.0;
    }
    stop_at(&plate.fade, (x - travel) / plate_w)
}

fn plate_layer(
    color: Hsla,
    glow: &[Stop],
    plate: &Plate,
    width: f32,
    travel: f32,
    corner: f32,
) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(travel))
        .w(px(width + plate.extra))
        .child(
            gradient_fill(color, glow)
                .fade(&plate.fade)
                .rounded_within(-travel, width, corner),
        )
}

#[derive(Clone, Copy)]
struct Rim<'a> {
    width: f32,
    height: f32,
    corner: f32,
    travel: f32,
    tint: Option<(Hsla, &'a [Stop])>,
}

fn rim_layer(color: Hsla, plate: &Plate, rim: Rim) -> gpui::Div {
    let Rim {
        width,
        height,
        corner,
        travel,
        tint,
    } = rim;
    let mut rim = div().absolute().inset_0().child(
        div()
            .absolute()
            .left(px(corner))
            .right(px(corner))
            .bottom_0()
            .h(px(LINE))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(travel - corner))
                    .w(px(width + plate.extra))
                    .child(gradient_fill(color, &[(0.0, 1.0), (1.0, 1.0)]).fade(&plate.fade)),
            ),
    );
    if corner <= 0.0 {
        return rim;
    }
    let slices = CORNER_TAPER.len() as f32;
    for right in [false, true] {
        let x = if right { width - corner } else { corner };
        let alpha = fade_at(plate, width, travel, x);
        if alpha <= 0.0 {
            continue;
        }
        let ring_color = tint.map_or(color, |(secondary, ramp)| {
            mix(color, secondary, stop_at(ramp, x / width.max(1.0)))
        });
        let mut box_ = div()
            .absolute()
            .bottom_0()
            .size(px(corner))
            .overflow_hidden()
            .opacity(alpha);
        box_ = if right { box_.right_0() } else { box_.left_0() };
        for (i, taper) in CORNER_TAPER.iter().enumerate() {
            let top = corner * i as f32 / slices;
            let bottom = corner * (1.0 - (i as f32 + 1.0) / slices);
            let mut ring = div()
                .absolute()
                .bottom(px(-bottom))
                .w(px(width))
                .h(px(height))
                .rounded(px(corner))
                .border(px(LINE))
                .border_color(ring_color);
            ring = if right { ring.right_0() } else { ring.left_0() };
            box_ = box_.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(top))
                    .bottom(px(bottom))
                    .opacity(*taper)
                    .overflow_hidden()
                    .child(ring),
            );
        }
        rim = rim.child(box_);
    }
    rim
}

fn layer_alphas(frame: LoadFrame) -> (f32, f32) {
    let opacity = frame.opacity.clamp(0.0, 1.0);
    let comet = frame.comet.clamp(0.0, 1.0);
    (opacity * (1.0 - comet), opacity * comet)
}

pub fn product(a: &[Stop], b: &[Stop]) -> Vec<Stop> {
    let mut at: Vec<f32> = a
        .iter()
        .chain(b)
        .map(|(x, _)| *x)
        .chain([0.0, 1.0])
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(0.0, 1.0))
        .collect();
    at.sort_by(f32::total_cmp);
    at.dedup_by(|x, y| (*x - *y).abs() < 1e-5);
    at.into_iter()
        .map(|x| (x, stop_at(a, x) * stop_at(b, x)))
        .collect()
}

pub fn sheen_alpha(frame: LoadFrame) -> f32 {
    SHEEN_STRENGTH * frame.glint.clamp(0.0, 1.0) * frame.opacity.clamp(0.0, 1.0)
}

pub fn toward_white(color: Hsla, t: f32) -> Hsla {
    let l = color.l + (1.0 - color.l) * t;
    let chroma = color.s * (1.0 - (2.0 * color.l - 1.0).abs()) * (1.0 - t);
    let room = 1.0 - (2.0 * l - 1.0).abs();
    Hsla {
        h: color.h,
        s: if room > 0.0 {
            (chroma / room).min(1.0)
        } else {
            0.0
        },
        l,
        a: color.a + (1.0 - color.a) * t,
    }
}

pub fn sheen_color(colors: LoadColors) -> Hsla {
    toward_white(colors.secondary, SHEEN_LIFT)
}

fn wash(color: Hsla, rows: &[Stop], across: &[Stop], width: f32, corner: f32) -> gpui::Div {
    div().absolute().inset_0().child(
        gradient_fill(color, rows)
            .fade(across)
            .rounded_within(0.0, width, corner),
    )
}

fn line_wash(color: Hsla, across: &[Stop], width: f32, corner: f32) -> gpui::Div {
    div()
        .absolute()
        .left(px(corner))
        .right(px(corner))
        .bottom_0()
        .h(px(LINE))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-corner))
                .w(px(width))
                .child(gradient_fill(color, &[(0.0, 1.0), (1.0, 1.0)]).fade(across)),
        )
}

pub fn layers(
    frame: LoadFrame,
    colors: LoadColors,
    width: f32,
    height: f32,
    radius: f32,
) -> gpui::Div {
    let corner = rim_radius(width, height, radius);
    let shapes = plates(width, height);
    let travel = -width * (1.0 - frame.filled);
    let (steady_alpha, comet_alpha) = layer_alphas(frame);
    let steady_color = colors.primary.opacity(steady_alpha);
    let comet_color = colors.primary.opacity(comet_alpha);
    let blending = colors.blends() && steady_alpha > 0.0;
    let ramp = blend_ramp(frame.filled, width);
    let tint_color = colors.secondary.opacity(steady_alpha);
    let glint = sheen_alpha(frame);
    let glow = drop_line(&lined(&GLOW, height));
    let tint_rows = blending.then(|| banded(&glow, height, TINT_BANDS));
    let sheen_rows = (glint > 0.0).then(|| banded(&glow, height, SHEEN_BANDS));
    let sheen = (glint > 0.0).then(|| sheen_band(frame.sheen, frame.filled, width));
    let rim = |tinted: bool| Rim {
        width,
        height,
        corner,
        travel,
        tint: tinted.then_some((tint_color, ramp.as_slice())),
    };
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .when(steady_alpha > 0.0, |this| {
            this.child(plate_layer(
                steady_color,
                &shapes.tail.glow,
                &shapes.tail,
                width,
                travel,
                corner,
            ))
            .child(plate_layer(
                steady_color,
                &drop_line(&shapes.cap.glow),
                &shapes.cap,
                width,
                travel,
                corner,
            ))
        })
        .when(comet_alpha > 0.0, |this| {
            this.child(plate_layer(
                comet_color,
                &drop_line(&shapes.comet.glow),
                &shapes.comet,
                width,
                travel,
                corner,
            ))
        })
        .when_some(tint_rows.as_ref(), |this, rows| {
            this.child(wash(tint_color, rows, &ramp, width, corner))
        })
        .when_some(
            sheen_rows.as_ref().zip(sheen.as_ref()),
            |this, (rows, band)| {
                this.child(wash(
                    sheen_color(colors).opacity(glint),
                    rows,
                    band,
                    width,
                    corner,
                ))
            },
        )
        .when(steady_alpha > 0.0, |this| {
            this.child(rim_layer(steady_color, &shapes.cap, rim(blending)))
        })
        .when(comet_alpha > 0.0, |this| {
            this.child(rim_layer(comet_color, &shapes.comet, rim(false)))
        })
        .when(blending, |this| {
            this.child(line_wash(tint_color, &ramp, width, corner))
        })
        .when_some(sheen.as_ref(), |this, band| {
            this.child(line_wash(
                sheen_color(colors).opacity(glint),
                band,
                width,
                corner,
            ))
        })
}

pub fn edge_layers(
    frame: LoadFrame,
    colors: LoadColors,
    width: f32,
    height: f32,
    side: &[Stop],
) -> gpui::Div {
    let shapes = plates(width, height);
    let travel = -width * (1.0 - frame.filled);
    let (steady_alpha, comet_alpha) = layer_alphas(frame);
    let glow = edge_glow(height);
    let blending = colors.blends() && steady_alpha > 0.0;
    let glint = sheen_alpha(frame);
    let tint_rows = blending.then(|| banded(&glow, height, TINT_BANDS));
    let sheen_rows = (glint > 0.0).then(|| banded(&glow, height, SHEEN_BANDS));
    let layer = |stops: &[Stop], plate: &Plate, alpha: f32| {
        div().absolute().inset_0().child(
            gradient_fill(colors.primary.opacity(alpha), stops)
                .fade(&front_fade(plate, width, travel, side)),
        )
    };
    let flat = |color: Hsla, rows: &[Stop], across: Vec<Stop>| {
        div()
            .absolute()
            .inset_0()
            .child(gradient_fill(color, rows).fade(&across))
    };
    div()
        .absolute()
        .inset_0()
        .when(steady_alpha > 0.0, |this| {
            this.child(layer(&tail_part(&glow), &shapes.tail, steady_alpha))
                .child(layer(&cap_part(&glow), &shapes.cap, steady_alpha))
        })
        .when(comet_alpha > 0.0, |this| {
            this.child(layer(&glow, &shapes.comet, comet_alpha))
        })
        .when_some(tint_rows.as_ref(), |this, rows| {
            this.child(flat(
                colors.secondary.opacity(steady_alpha),
                rows,
                product(side, &blend_ramp(frame.filled, width)),
            ))
        })
        .when_some(sheen_rows.as_ref(), |this, rows| {
            this.child(flat(
                sheen_color(colors).opacity(glint),
                rows,
                product(side, &sheen_band(frame.sheen, frame.filled, width)),
            ))
        })
}

#[derive(IntoElement)]
pub struct FieldLoadFill {
    pub id: ElementId,
    pub loading: bool,
    pub progress: f32,
    pub width: f32,
    pub height: f32,
    pub colors: LoadColors,
    pub radius: f32,
}

impl RenderOnce for FieldLoadFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = motion_clock::now();
        let still = cx.reduce_motion();
        let state = window.use_keyed_state(self.id, cx, |_, _| LoadFill::new(now));
        let (frame, shown, animating) = state.update(cx, |fill, _| {
            fill.sync(self.loading, self.progress, self.width, now, still);
            (fill.frame(now), fill.shown(now), fill.animating(now))
        });
        if animating {
            window.request_animation_frame();
        }
        div()
            .absolute()
            .inset_0()
            .when(shown && frame.opacity > 0.0, |this| {
                this.child(layers(
                    frame,
                    self.colors,
                    self.width,
                    self.height,
                    self.radius,
                ))
            })
    }
}
