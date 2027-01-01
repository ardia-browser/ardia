use resvg::tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

pub fn stroke_bgra(
    pixels: &mut [u8],
    [width, height]: [usize; 2],
    points: impl IntoIterator<Item = [f32; 2]>,
    [red, green, blue]: [u8; 3],
    thickness: f32,
) -> Option<()> {
    let mut surface = PixmapMut::from_bytes(pixels, width as u32, height as u32)?;
    let mut points = points.into_iter();
    let [x, y] = points.next()?;
    let mut path = PathBuilder::new();
    path.move_to(x, y);
    for [x, y] in points {
        path.line_to(x, y);
    }
    let mut paint = Paint::default();
    paint.set_color_rgba8(blue, green, red, 230);
    let stroke = Stroke {
        width: thickness,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    surface.data_mut().fill(0);
    surface.stroke_path(
        &path.finish()?,
        &paint,
        &stroke,
        Transform::identity(),
        None,
    );
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_surface_contains_only_the_current_translucent_stroke() {
        let mut pixels = vec![255; 32 * 32 * 4];
        stroke_bgra(
            &mut pixels,
            [32, 32],
            [[8., 8.], [24., 8.], [24., 24.]],
            [255, 0, 0],
            4.,
        )
        .unwrap();
        let at = |x: usize, y: usize| {
            let start = (y * 32 + x) * 4;
            &pixels[start..start + 4]
        };
        assert_eq!(at(4, 8), [0; 4]);
        assert_eq!(at(7, 8), [0, 0, 230, 230]);
        assert_eq!(at(24, 8), [0, 0, 230, 230]);
        assert_eq!(at(24, 16), [0, 0, 230, 230]);
        assert_eq!(at(16, 16), [0; 4]);
    }
}
