use gpui::{
    BackdropAppearance, BackdropGradient, BackdropGradients, BackdropLayerSpec, Background, Bounds,
    ColorSpace, ContentMask, IntoElement, Pixels, Point, Rgba, Styled, canvas, fill,
    linear_color_stop, linear_gradient, point, px, size,
};

const SPEC_GRADIENT_STOPS: usize = 3;
const DEGENERATE_GRADIENT_LENGTH: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallbackBackdrop {
    pub spec: BackdropLayerSpec,
    pub gradients: BackdropGradients,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FallbackFill {
    Solid(Rgba),
    Gradient {
        angle: f32,
        from: (Rgba, f32),
        to: (Rgba, f32),
        color_space: ColorSpace,
    },
}

impl FallbackFill {
    pub fn background(self) -> Background {
        match self {
            FallbackFill::Solid(color) => color.into(),
            FallbackFill::Gradient {
                angle,
                from,
                to,
                color_space,
            } => linear_gradient(
                angle,
                linear_color_stop(from.0, from.1),
                linear_color_stop(to.0, to.1),
            )
            .color_space(color_space),
        }
    }

    fn is_visible(&self) -> bool {
        match self {
            FallbackFill::Solid(color) => color.a > 0.0,
            FallbackFill::Gradient { from, to, .. } => from.0.a > 0.0 || to.0.a > 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallbackLayer {
    pub bounds: Bounds<Pixels>,
    pub fill: FallbackFill,
}

impl FallbackBackdrop {
    pub fn dark(&self) -> bool {
        self.spec.appearance != BackdropAppearance::Light
    }

    pub fn material(&self) -> Rgba {
        let grey = ardia_theme::profile_theme::backdrop_under_grey(0.0, self.dark()) as f32;
        Rgba {
            r: grey,
            g: grey,
            b: grey,
            a: 1.0,
        }
    }

    pub fn overlay_opacity(&self) -> f32 {
        if self.active {
            self.spec.active_opacity
        } else {
            self.spec.inactive_opacity
        }
    }

    pub fn base_gradient(&self, frame: Bounds<Pixels>) -> BackdropGradient {
        self.gradients.base.unwrap_or_else(|| {
            let (start, end) = spec_gradient_points(
                self.spec.gradient_angle,
                f32::from(frame.size.width),
                f32::from(frame.size.height),
            );
            BackdropGradient::new(
                [self.spec.top, self.spec.mid, self.spec.bottom]
                    .into_iter()
                    .zip(self.spec.gradient_stops),
                start,
                end,
            )
        })
    }

    pub fn layers(&self, frame: Bounds<Pixels>) -> Vec<FallbackLayer> {
        let overlay = self.overlay_opacity();
        let group = overlay * self.gradients.opacity.clamp(0.0, 1.0);
        let base = self.base_gradient(frame);
        let mut layers = vec![FallbackLayer {
            bounds: frame,
            fill: FallbackFill::Solid(self.material()),
        }];
        layers.extend(
            [
                Some(FallbackLayer {
                    bounds: frame,
                    fill: FallbackFill::Solid(faded(self.spec.base_tint, overlay)),
                }),
                gradient_layer(&base, frame, group),
                self.gradients
                    .overlay
                    .as_ref()
                    .and_then(|gradient| gradient_layer(gradient, frame, group)),
            ]
            .into_iter()
            .flatten()
            .filter(|layer| layer.fill.is_visible()),
        );
        layers
    }

    pub fn element(self) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |frame, (), window, _| {
                window.with_content_mask(Some(ContentMask { bounds: frame }), |window| {
                    for layer in self.layers(frame) {
                        window.paint_quad(fill(layer.bounds, layer.fill.background()));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

fn faded(color: Rgba, opacity: f32) -> Rgba {
    Rgba {
        a: (color.a * opacity).clamp(0.0, 1.0),
        ..color
    }
}

pub fn spec_gradient_points(angle: f32, width: f32, height: f32) -> ([f32; 2], [f32; 2]) {
    let radians = angle.to_radians();
    let (dx, dy) = (radians.sin(), radians.cos());
    let (reach_x, reach_y) = if width > 0.0 && height > 0.0 {
        let half = (width * dx.abs() + height * dy.abs()) / 2.0;
        (dx * half / width, dy * half / height)
    } else {
        (dx / 2.0, dy / 2.0)
    };
    (
        [0.5 - reach_x, 0.5 - reach_y],
        [0.5 + reach_x, 0.5 + reach_y],
    )
}

fn unit_to_frame(frame: Bounds<Pixels>, unit: [f32; 2]) -> Point<f32> {
    point(
        f32::from(frame.origin.x) + unit[0] * f32::from(frame.size.width),
        f32::from(frame.origin.y) + (1.0 - unit[1]) * f32::from(frame.size.height),
    )
}

pub fn gradient_layer(
    gradient: &BackdropGradient,
    frame: Bounds<Pixels>,
    opacity: f32,
) -> Option<FallbackLayer> {
    let colors = gradient.colors();
    let locations = gradient.locations();
    let (first, last) = (*colors.first()?, *colors.last()?);
    let (first_at, last_at) = (*locations.first()?, *locations.last()?);
    let start = unit_to_frame(frame, gradient.start_point());
    let end = unit_to_frame(frame, gradient.end_point());
    let along = |at: f32| {
        point(
            start.x + (end.x - start.x) * at,
            start.y + (end.y - start.y) * at,
        )
    };
    let (from, to) = (along(first_at), along(last_at));
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let length = dx.hypot(dy);
    if !length.is_finite() || length < DEGENERATE_GRADIENT_LENGTH {
        return Some(FallbackLayer {
            bounds: frame,
            fill: FallbackFill::Solid(faded(last, opacity)),
        });
    }
    let middle = point((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    let corners = [
        frame.origin,
        frame.top_right(),
        frame.bottom_left(),
        frame.bottom_right(),
    ];
    let reach = corners
        .iter()
        .map(|corner| (f32::from(corner.x) - middle.x).hypot(f32::from(corner.y) - middle.y))
        .fold(length / 2.0, f32::max);
    let side = 2.0 * reach;
    let span = length / side;
    Some(FallbackLayer {
        bounds: Bounds::new(
            point(px(middle.x - reach), px(middle.y - reach)),
            size(px(side), px(side)),
        ),
        fill: FallbackFill::Gradient {
            angle: dx.atan2(-dy).to_degrees().rem_euclid(360.0),
            from: (faded(first, opacity), 0.5 - span / 2.0),
            to: (faded(last, opacity), 0.5 + span / 2.0),
            color_space: if gradient.len() > SPEC_GRADIENT_STOPS {
                ColorSpace::Oklab
            } else {
                ColorSpace::Srgb
            },
        },
    })
}

#[cfg(test)]
pub(crate) fn srgb_sample(layer: &FallbackLayer, at: Point<f32>) -> Rgba {
    let (angle, from, to) = match layer.fill {
        FallbackFill::Solid(color) => return color,
        FallbackFill::Gradient {
            angle, from, to, ..
        } => (angle, from, to),
    };
    let radians = (angle - 90.0).to_radians();
    let direction = (radians.cos(), radians.sin());
    let center = layer.bounds.center();
    let side = f32::from(layer.bounds.size.width);
    let raw = ((at.x - f32::from(center.x)) * direction.0
        + (at.y - f32::from(center.y)) * direction.1)
        / side
        + 0.5;
    let t = ((raw - from.1) / (to.1 - from.1)).clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Rgba {
        r: lerp(from.0.r, to.0.r),
        g: lerp(from.0.g, to.0.g),
        b: lerp(from.0.b, to.0.b),
        a: lerp(from.0.a, to.0.a),
    }
}

#[cfg(test)]
pub(crate) fn srgb_composite(layers: &[FallbackLayer], at: Point<f32>) -> Rgba {
    layers.iter().fold(
        Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
        |under, layer| {
            let over = srgb_sample(layer, at);
            let mix = |top: f32, bottom: f32| top * over.a + bottom * (1.0 - over.a);
            Rgba {
                r: mix(over.r, under.r),
                g: mix(over.g, under.g),
                b: mix(over.b, under.b),
                a: 1.0,
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Bounds<Pixels> {
        Bounds::new(point(px(0.0), px(0.0)), size(px(1200.0), px(760.0)))
    }

    fn color(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }

    fn close(a: Rgba, b: Rgba) -> bool {
        [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
            .iter()
            .all(|(x, y)| (x - y).abs() < 2e-3)
    }

    #[test]
    fn the_material_is_an_opaque_grey_that_follows_the_appearance() {
        let dark = FallbackBackdrop {
            spec: BackdropLayerSpec::treatment(BackdropAppearance::Dark, color(0.5, 0.2, 0.2, 1.0)),
            gradients: BackdropGradients::default(),
            active: true,
        };
        let light = FallbackBackdrop {
            spec: BackdropLayerSpec::treatment(
                BackdropAppearance::Light,
                color(0.5, 0.2, 0.2, 1.0),
            ),
            ..dark
        };
        assert_eq!(dark.material().a, 1.0);
        assert_eq!(light.material().a, 1.0);
        assert!(dark.material().r < 0.3, "{:?}", dark.material());
        assert!(light.material().r > 0.8, "{:?}", light.material());
        let layers = dark.layers(frame());
        assert_eq!(layers[0].bounds, frame());
        assert_eq!(layers[0].fill, FallbackFill::Solid(dark.material()));
        assert_eq!(
            layers[1].fill,
            FallbackFill::Solid(dark.spec.base_tint),
            "the base tint sits right above the material"
        );
    }

    #[test]
    fn a_gradient_layer_lands_its_end_colours_where_core_animation_does() {
        let top = color(1.0, 0.0, 0.0, 1.0);
        let bottom = color(0.0, 0.0, 1.0, 1.0);
        for angle in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 300.0] {
            let (start, end) = spec_gradient_points(angle, 1200.0, 760.0);
            let gradient = BackdropGradient::even(&[top, bottom], start, end);
            let layer = gradient_layer(&gradient, frame(), 1.0).expect("a layer");
            let start_px = unit_to_frame(frame(), start);
            let end_px = unit_to_frame(frame(), end);
            assert!(
                close(srgb_sample(&layer, start_px), top),
                "angle {angle}: the start point shows the first colour"
            );
            assert!(
                close(srgb_sample(&layer, end_px), bottom),
                "angle {angle}: the end point shows the last colour"
            );
            let middle = point((start_px.x + end_px.x) / 2.0, (start_px.y + end_px.y) / 2.0);
            assert!(
                close(srgb_sample(&layer, middle), color(0.5, 0.0, 0.5, 1.0)),
                "angle {angle}: halfway is an even mix"
            );
            let covers = |corner: Point<Pixels>| layer.bounds.contains(&corner);
            assert!(
                [
                    frame().origin,
                    frame().top_right(),
                    frame().bottom_left(),
                    frame().bottom_right()
                ]
                .into_iter()
                .all(|corner| {
                    covers(point(
                        corner.x.clamp(px(1.0), px(1199.0)),
                        corner.y.clamp(px(1.0), px(759.0)),
                    ))
                }),
                "angle {angle}: the gradient square covers the whole window"
            );
        }
    }

    #[test]
    fn a_top_to_bottom_spec_gradient_runs_down_the_window() {
        let (start, end) = spec_gradient_points(180.0, 1200.0, 760.0);
        let gradient = BackdropGradient::even(
            &[color(1.0, 1.0, 1.0, 1.0), color(0.0, 0.0, 0.0, 1.0)],
            start,
            end,
        );
        let layer = gradient_layer(&gradient, frame(), 1.0).expect("a layer");
        assert!(close(
            srgb_sample(&layer, point(600.0, 0.0)),
            color(1.0, 1.0, 1.0, 1.0)
        ));
        assert!(close(
            srgb_sample(&layer, point(600.0, 760.0)),
            color(0.0, 0.0, 0.0, 1.0)
        ));
    }

    #[test]
    fn theme_gradients_mix_in_oklab_and_fade_with_their_group() {
        let colors = [
            color(0.2, 0.7, 0.4, 1.0),
            color(0.9, 0.3, 0.6, 1.0),
            color(0.1, 0.1, 0.9, 1.0),
        ];
        let gradients = BackdropGradients::arc(135.0, &colors, [1200.0, 760.0]).opacity(0.5);
        let backdrop = FallbackBackdrop {
            spec: BackdropLayerSpec::treatment(BackdropAppearance::Dark, colors[0]),
            gradients,
            active: true,
        };
        let layers = backdrop.layers(frame());
        let gradient_fills: Vec<_> = layers
            .iter()
            .filter_map(|layer| match layer.fill {
                FallbackFill::Gradient {
                    from,
                    to,
                    color_space,
                    ..
                } => Some((from, to, color_space)),
                FallbackFill::Solid(_) => None,
            })
            .collect();
        assert_eq!(
            gradient_fills.len(),
            2,
            "the base and overlay gradients both paint"
        );
        let (from, to, space) = gradient_fills[0];
        assert_eq!(space, ColorSpace::Oklab);
        assert!((from.0.a - 0.5).abs() < 1e-4 && (to.0.a - 0.5).abs() < 1e-4);
        assert!((from.0.g - colors[0].g).abs() < 1e-3);
        let (overlay_from, overlay_to, overlay_space) = gradient_fills[1];
        assert_eq!(overlay_space, ColorSpace::Srgb);
        assert_eq!(overlay_from.0.a, 0.0);
        assert!((overlay_to.0.a - 0.5).abs() < 1e-4);
    }

    #[test]
    fn an_inactive_window_uses_the_inactive_opacity() {
        let spec = BackdropLayerSpec {
            active_opacity: 1.0,
            inactive_opacity: 0.4,
            ..BackdropLayerSpec::treatment(BackdropAppearance::Light, color(0.3, 0.5, 0.9, 1.0))
        };
        let active = FallbackBackdrop {
            spec,
            gradients: BackdropGradients::default(),
            active: true,
        };
        let inactive = FallbackBackdrop {
            active: false,
            ..active
        };
        let tint = |backdrop: &FallbackBackdrop| match backdrop.layers(frame())[1].fill {
            FallbackFill::Solid(color) => color,
            other => panic!("a solid tint: {other:?}"),
        };
        assert!((tint(&active).a - spec.base_tint.a).abs() < 1e-5);
        assert!((tint(&inactive).a - spec.base_tint.a * 0.4).abs() < 1e-5);
        assert_eq!(
            inactive.layers(frame())[0].fill,
            FallbackFill::Solid(inactive.material()),
            "the material under the tint stays opaque"
        );
    }
}
