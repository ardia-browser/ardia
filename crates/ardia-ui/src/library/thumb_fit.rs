pub const MAX_THUMBNAIL_POINTS: f32 = 1024.0;
pub const LONGEST_SHOWN_ASPECT: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelSize {
    pub width: f32,
    pub height: f32,
}

impl PixelSize {
    pub fn valid(self) -> bool {
        self.width.is_finite() && self.height.is_finite() && self.width > 0.0 && self.height > 0.0
    }

    pub fn aspect(self) -> f32 {
        self.width / self.height
    }
}

pub fn shown_aspect(aspect: f32) -> f32 {
    aspect.clamp(1.0 / LONGEST_SHOWN_ASPECT, LONGEST_SHOWN_ASPECT)
}

pub fn crops_to_show(aspect: f32) -> bool {
    shown_aspect(aspect) != aspect
}

pub fn fit_in_box(side: f32, aspect: f32) -> PixelSize {
    let shown = shown_aspect(aspect);
    if shown >= 1.0 {
        PixelSize {
            width: side,
            height: side / shown,
        }
    } else {
        PixelSize {
            width: side * shown,
            height: side,
        }
    }
}

pub fn sharper_points(points: f32, size: PixelSize) -> Option<f32> {
    if !size.valid() {
        return None;
    }
    let stretch = (size.width / size.height).max(size.height / size.width);
    if !stretch.is_finite() || stretch <= LONGEST_SHOWN_ASPECT {
        return None;
    }
    let wanted = MAX_THUMBNAIL_POINTS.min((points * stretch).ceil());
    (wanted > points).then_some(wanted)
}

pub fn thumbnail_pixels(points: f32, scale: f32) -> u32 {
    let pixels = (points * scale.max(1.0)).ceil();
    if pixels.is_finite() && pixels >= 1.0 {
        (pixels as u32).min(2048)
    } else {
        1
    }
}

pub fn dimensions_label(size: PixelSize) -> String {
    format!("{} \u{d7} {}", size.width, size.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: f32, height: f32) -> PixelSize {
        PixelSize { width, height }
    }

    #[test]
    fn an_ordinary_picture_fits_its_box_whole() {
        assert_eq!(fit_in_box(120.0, 3.0 / 2.0), size(120.0, 80.0));
        assert_eq!(fit_in_box(120.0, 2.0 / 3.0), size(80.0, 120.0));
        assert!(!crops_to_show(1.5));
    }

    #[test]
    fn a_panorama_shows_as_a_three_to_one_strip() {
        assert_eq!(fit_in_box(120.0, 30.0), size(120.0, 40.0));
        assert_eq!(fit_in_box(120.0, 1.0 / 30.0), size(40.0, 120.0));
        assert!(crops_to_show(30.0));
        assert!(crops_to_show(1.0 / 30.0));
    }

    #[test]
    fn a_panorama_is_asked_for_again_large_enough_to_crop_sharply() {
        assert_eq!(
            sharper_points(116.0, size(232.0, 8.0)),
            Some(MAX_THUMBNAIL_POINTS)
        );
        assert_eq!(sharper_points(116.0, size(58.0, 232.0)), Some(464.0));
        assert_eq!(sharper_points(116.0, size(232.0, 155.0)), None);
        assert_eq!(
            sharper_points(MAX_THUMBNAIL_POINTS, size(2048.0, 68.0)),
            None
        );
    }

    #[test]
    fn nonsense_sizes_are_refused() {
        assert_eq!(
            dimensions_label(size(12000.0, 12000.0)),
            "12000 \u{d7} 12000"
        );
        assert!(size(8192.0, 8192.0).valid());
        for bad in [
            size(0.0, 5.0),
            size(f32::NAN, 5.0),
            size(5.0, -1.0),
            size(f32::INFINITY, 1.0),
        ] {
            assert!(!bad.valid());
            assert_eq!(sharper_points(116.0, bad), None);
        }
    }

    #[test]
    fn requested_pixels_follow_the_screen_scale_within_the_native_cap() {
        assert_eq!(thumbnail_pixels(116.0, 2.0), 232);
        assert_eq!(thumbnail_pixels(116.0, 0.5), 116);
        assert_eq!(thumbnail_pixels(4000.0, 2.0), 2048);
        assert_eq!(thumbnail_pixels(f32::NAN, 2.0), 1);
    }
}
