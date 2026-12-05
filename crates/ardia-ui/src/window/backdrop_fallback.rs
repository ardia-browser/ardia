use std::sync::Arc;

use gpui::{
    BackdropAppearance, BackdropGradient, BackdropGradients, BackdropLayerSpec, Corners,
    IntoElement, RenderImage, Rgba, Styled, canvas,
};
use image::RgbaImage;

use crate::window::backdrop::sample_gradient;

pub const RASTER_LONG_SIDE: f32 = 128.0;
const DEGENERATE_GRADIENT_LENGTH: f32 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallbackBackdrop {
    pub spec: BackdropLayerSpec,
    pub gradients: BackdropGradients,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Premultiplied {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Premultiplied {
    fn of(color: Rgba) -> Self {
        let a = color.a.clamp(0.0, 1.0);
        Self {
            r: color.r.clamp(0.0, 1.0) * a,
            g: color.g.clamp(0.0, 1.0) * a,
            b: color.b.clamp(0.0, 1.0) * a,
            a,
        }
    }

    fn over(self, under: Self) -> Self {
        let rest = 1.0 - self.a;
        Self {
            r: self.r + under.r * rest,
            g: self.g + under.g * rest,
            b: self.b + under.b * rest,
            a: self.a + under.a * rest,
        }
    }

    fn scaled(self, opacity: f32) -> Self {
        let opacity = opacity.clamp(0.0, 1.0);
        Self {
            r: self.r * opacity,
            g: self.g * opacity,
            b: self.b * opacity,
            a: self.a * opacity,
        }
    }

    fn opaque(self) -> Rgba {
        Rgba {
            r: self.r.clamp(0.0, 1.0),
            g: self.g.clamp(0.0, 1.0),
            b: self.b.clamp(0.0, 1.0),
            a: 1.0,
        }
    }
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

    pub fn base_gradient(&self, size: [f32; 2]) -> BackdropGradient {
        self.gradients.base.unwrap_or_else(|| {
            let (start, end) = spec_gradient_points(self.spec.gradient_angle, size[0], size[1]);
            BackdropGradient::new(
                [self.spec.top, self.spec.mid, self.spec.bottom]
                    .into_iter()
                    .zip(self.spec.gradient_stops),
                start,
                end,
            )
        })
    }

    pub fn color_at(&self, at: [f32; 2], size: [f32; 2]) -> Rgba {
        self.shade(&self.base_gradient(size), at, size)
    }

    fn shade(&self, base: &BackdropGradient, at: [f32; 2], size: [f32; 2]) -> Rgba {
        let base = Premultiplied::of(gradient_color(base, at, size));
        let group = match &self.gradients.overlay {
            Some(overlay) => Premultiplied::of(gradient_color(overlay, at, size)).over(base),
            None => base,
        }
        .scaled(self.gradients.opacity);
        let stack = group.over(Premultiplied::of(self.spec.base_tint));
        stack
            .scaled(self.overlay_opacity())
            .over(Premultiplied::of(self.material()))
            .opaque()
    }

    pub fn raster_size(size: [f32; 2]) -> [u32; 2] {
        let [width, height] = size.map(|side| if side.is_finite() { side.max(1.0) } else { 1.0 });
        let scale = RASTER_LONG_SIDE / width.max(height);
        [width, height].map(|side| (side * scale).round().clamp(1.0, RASTER_LONG_SIDE) as u32)
    }

    pub fn raster(&self, size: [f32; 2]) -> RgbaImage {
        let [columns, rows] = Self::raster_size(size);
        let base = self.base_gradient(size);
        RgbaImage::from_fn(columns, rows, |column, row| {
            let at = [
                (column as f32 + 0.5) / columns as f32 * size[0],
                (row as f32 + 0.5) / rows as f32 * size[1],
            ];
            let color = self.shade(&base, at, size);
            let byte = |value: f32| (value * 255.0).round() as u8;
            image::Rgba([byte(color.r), byte(color.g), byte(color.b), 255])
        })
    }

    pub fn image(&self, size: [f32; 2]) -> Arc<RenderImage> {
        Arc::new(RenderImage::new([image::Frame::new(
            crate::content::drag_card::bgra_from_rgba(self.raster(size)),
        )]))
    }
}

pub fn element(image: Arc<RenderImage>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |frame, (), window, _| {
            if let Err(error) =
                window.paint_image(frame, frame, Corners::default(), image, 0, false)
            {
                log::warn!("the window backdrop could not paint: {error:#}");
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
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

pub fn gradient_position(gradient: &BackdropGradient, at: [f32; 2], size: [f32; 2]) -> f32 {
    let point = |unit: [f32; 2]| [unit[0] * size[0], (1.0 - unit[1]) * size[1]];
    let start = point(gradient.start_point());
    let end = point(gradient.end_point());
    let axis = [end[0] - start[0], end[1] - start[1]];
    let length = axis[0] * axis[0] + axis[1] * axis[1];
    if !length.is_finite() || length < DEGENERATE_GRADIENT_LENGTH {
        return 1.0;
    }
    ((at[0] - start[0]) * axis[0] + (at[1] - start[1]) * axis[1]) / length
}

pub fn gradient_color(gradient: &BackdropGradient, at: [f32; 2], size: [f32; 2]) -> Rgba {
    if gradient.is_empty() {
        return Rgba::default();
    }
    sample_gradient(gradient, gradient_position(gradient, at, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [1200.0, 760.0];

    fn color(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }

    fn close(a: Rgba, b: Rgba) -> bool {
        [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
            .iter()
            .all(|(x, y)| (x - y).abs() < 2e-3)
    }

    fn clear_spec(appearance: BackdropAppearance) -> BackdropLayerSpec {
        BackdropLayerSpec {
            top: Rgba::default(),
            mid: Rgba::default(),
            bottom: Rgba::default(),
            base_tint: Rgba::default(),
            ..BackdropLayerSpec::treatment(appearance, color(0.5, 0.5, 0.5, 1.0))
        }
    }

    fn over_material(backdrop: &FallbackBackdrop, top: Rgba, alpha: f32) -> Rgba {
        let material = backdrop.material();
        color(
            top.r * alpha + material.r * (1.0 - alpha),
            top.g * alpha + material.g * (1.0 - alpha),
            top.b * alpha + material.b * (1.0 - alpha),
            1.0,
        )
    }

    #[test]
    fn the_material_is_an_opaque_grey_that_follows_the_appearance() {
        let dark = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Dark),
            gradients: BackdropGradients::default(),
            active: true,
        };
        let light = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Light),
            ..dark
        };
        assert!(dark.material().r < 0.3, "{:?}", dark.material());
        assert!(light.material().r > 0.8, "{:?}", light.material());
        assert!(close(dark.color_at([600.0, 380.0], SIZE), dark.material()));
        assert!(close(light.color_at([10.0, 10.0], SIZE), light.material()));
    }

    #[test]
    fn the_base_tint_sits_on_the_material() {
        let tint = color(0.0, 0.0, 0.0, 0.4);
        let backdrop = FallbackBackdrop {
            spec: BackdropLayerSpec {
                base_tint: tint,
                ..clear_spec(BackdropAppearance::Light)
            },
            gradients: BackdropGradients::default(),
            active: true,
        };
        assert!(close(
            backdrop.color_at([300.0, 300.0], SIZE),
            over_material(&backdrop, tint, 0.4)
        ));
    }

    #[test]
    fn gradients_land_their_end_colours_where_core_animation_does() {
        let top = color(1.0, 0.0, 0.0, 1.0);
        let bottom = color(0.0, 0.0, 1.0, 1.0);
        for angle in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 300.0] {
            let (start, end) = spec_gradient_points(angle, SIZE[0], SIZE[1]);
            let gradient = BackdropGradient::even(&[top, bottom], start, end);
            let at = |unit: [f32; 2]| [unit[0] * SIZE[0], (1.0 - unit[1]) * SIZE[1]];
            let (from, to) = (at(start), at(end));
            assert!(
                close(gradient_color(&gradient, from, SIZE), top),
                "angle {angle}: the start point shows the first colour"
            );
            assert!(
                close(gradient_color(&gradient, to, SIZE), bottom),
                "angle {angle}: the end point shows the last colour"
            );
            let middle = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
            assert!(
                close(
                    gradient_color(&gradient, middle, SIZE),
                    color(0.5, 0.0, 0.5, 1.0)
                ),
                "angle {angle}: halfway is an even mix"
            );
        }
    }

    #[test]
    fn a_top_to_bottom_spec_gradient_runs_down_the_window() {
        let backdrop = FallbackBackdrop {
            spec: BackdropLayerSpec {
                top: color(1.0, 1.0, 1.0, 1.0),
                mid: color(0.5, 0.5, 0.5, 1.0),
                bottom: color(0.0, 0.0, 0.0, 1.0),
                gradient_angle: 180.0,
                ..clear_spec(BackdropAppearance::Dark)
            },
            gradients: BackdropGradients::default(),
            active: true,
        };
        assert!(close(
            backdrop.color_at([600.0, 0.0], SIZE),
            color(1.0, 1.0, 1.0, 1.0)
        ));
        assert!(close(
            backdrop.color_at([600.0, 760.0], SIZE),
            color(0.0, 0.0, 0.0, 1.0)
        ));
    }

    #[test]
    fn interior_stops_survive_where_the_ends_match() {
        let black = color(0.0, 0.0, 0.0, 1.0);
        let white = color(1.0, 1.0, 1.0, 1.0);
        let gradients = BackdropGradients {
            base: Some(BackdropGradient::even(
                &[black, white, black],
                [0.5, 1.0],
                [0.5, 0.0],
            )),
            overlay: None,
            opacity: 1.0,
        };
        let backdrop = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Dark),
            gradients,
            active: true,
        };
        assert!(close(backdrop.color_at([600.0, 0.0], SIZE), black));
        assert!(close(backdrop.color_at([600.0, 760.0], SIZE), black));
        assert!(
            close(backdrop.color_at([600.0, 380.0], SIZE), white),
            "the white interior stop shows halfway down: {:?}",
            backdrop.color_at([600.0, 380.0], SIZE)
        );
    }

    #[test]
    fn a_profile_swipe_keeps_the_interior_of_its_cross_faded_gradient() {
        let black = color(0.0, 0.0, 0.0, 1.0);
        let white = color(1.0, 1.0, 1.0, 1.0);
        let from = BackdropGradients {
            base: Some(BackdropGradient::even(
                &[black, black],
                [0.5, 1.0],
                [0.5, 0.0],
            )),
            overlay: None,
            opacity: 1.0,
        };
        let to = BackdropGradients {
            base: Some(BackdropGradient::even(
                &[black, white, black],
                [0.5, 1.0],
                [0.5, 0.0],
            )),
            overlay: None,
            opacity: 1.0,
        };
        let halfway = crate::window::backdrop::blend_gradients(&from, &to, 0.5);
        let backdrop = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Dark),
            gradients: halfway,
            active: true,
        };
        let middle = backdrop.color_at([600.0, 380.0], SIZE);
        assert!(close(backdrop.color_at([600.0, 0.0], SIZE), black));
        assert!(
            close(middle, color(0.5, 0.5, 0.5, 1.0)),
            "halfway through the swipe the interior is half lit: {middle:?}"
        );
    }

    #[test]
    fn a_translucent_theme_fades_its_gradients_as_one_group() {
        let red = color(1.0, 0.0, 0.0, 1.0);
        let blue = color(0.0, 0.0, 1.0, 1.0);
        let gradients = BackdropGradients {
            base: Some(BackdropGradient::even(&[red, red], [0.0, 1.0], [1.0, 0.0])),
            overlay: Some(BackdropGradient::even(
                &[blue, blue],
                [0.0, 1.0],
                [1.0, 0.0],
            )),
            opacity: 0.5,
        };
        let backdrop = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Dark),
            gradients,
            active: true,
        };
        let shown = backdrop.color_at([600.0, 380.0], SIZE);
        assert!(
            close(shown, over_material(&backdrop, blue, 0.5)),
            "the opaque overlay hides the base before the group fades, so no red shows: {shown:?}"
        );
    }

    #[test]
    fn theme_gradients_follow_their_oklab_stops() {
        let colors = [
            color(0.2, 0.7, 0.4, 1.0),
            color(0.9, 0.3, 0.6, 1.0),
            color(0.1, 0.1, 0.9, 1.0),
        ];
        let gradients = BackdropGradients::arc(135.0, &colors, SIZE);
        let base = gradients.base.expect("a base");
        assert!(base.len() > 3);
        let backdrop = FallbackBackdrop {
            spec: clear_spec(BackdropAppearance::Dark),
            gradients: BackdropGradients {
                overlay: None,
                ..gradients
            },
            active: true,
        };
        for at in [[100.0, 100.0], [600.0, 380.0], [1100.0, 700.0]] {
            let expected = sample_gradient(&base, gradient_position(&base, at, SIZE));
            assert!(close(
                backdrop.color_at(at, SIZE),
                Rgba { a: 1.0, ..expected }
            ));
        }
    }

    #[test]
    fn an_inactive_window_uses_the_inactive_opacity() {
        let tint = color(0.0, 0.0, 0.0, 0.6);
        let spec = BackdropLayerSpec {
            base_tint: tint,
            active_opacity: 1.0,
            inactive_opacity: 0.5,
            ..clear_spec(BackdropAppearance::Light)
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
        assert!(close(
            active.color_at([10.0, 10.0], SIZE),
            over_material(&active, tint, 0.6)
        ));
        assert!(close(
            inactive.color_at([10.0, 10.0], SIZE),
            over_material(&inactive, tint, 0.3)
        ));
    }

    #[test]
    fn the_raster_keeps_the_window_aspect_and_is_opaque() {
        assert_eq!(FallbackBackdrop::raster_size(SIZE), [128, 81]);
        assert_eq!(FallbackBackdrop::raster_size([400.0, 900.0]), [57, 128]);
        assert_eq!(FallbackBackdrop::raster_size([0.0, 0.0]), [128, 128]);
        let backdrop = FallbackBackdrop {
            spec: BackdropLayerSpec {
                top: color(1.0, 1.0, 1.0, 1.0),
                mid: color(0.5, 0.5, 0.5, 1.0),
                bottom: color(0.0, 0.0, 0.0, 1.0),
                gradient_angle: 180.0,
                ..clear_spec(BackdropAppearance::Dark)
            },
            gradients: BackdropGradients::default(),
            active: true,
        };
        let raster = backdrop.raster(SIZE);
        assert_eq!(raster.dimensions(), (128, 81));
        assert!(raster.pixels().all(|pixel| pixel.0[3] == 255));
        assert!(raster.get_pixel(64, 0).0[0] > 240);
        assert!(raster.get_pixel(64, 80).0[0] < 15);
    }
}
