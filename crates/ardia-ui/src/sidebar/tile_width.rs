use std::collections::HashMap;
use std::time::Instant;

use crate::sidebar::drag_motion::Slide;

pub const TILE_WIDTH_RESPONSE: f32 = 0.3;

pub fn tile_width_omega() -> f32 {
    std::f32::consts::TAU / TILE_WIDTH_RESPONSE
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridShape {
    pub count: usize,
    pub inner: f32,
    pub columns: usize,
}

#[derive(Clone, Copy, Debug)]
struct TileWidth {
    shape: GridShape,
    slide: Slide,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownWidth {
    pub width: f32,
    pub moving: bool,
}

impl ShownWidth {
    fn at_rest(width: f32) -> Self {
        ShownWidth {
            width,
            moving: false,
        }
    }
}

crate::window::forget::window_state! {
    static WIDTHS: HashMap<String, HashMap<String, TileWidth>>;
}

pub fn step(
    previous: Option<(GridShape, Slide)>,
    shape: GridShape,
    target: f32,
    fitting: f32,
    still: bool,
    now: Instant,
) -> (Slide, ShownWidth) {
    let jump = |slide: Slide| {
        let resting = Slide {
            from: target,
            to: target,
            since: now,
            ..slide
        };
        (resting, ShownWidth::at_rest(target))
    };
    let Some((before, mut slide)) = previous else {
        return jump(Slide::resting(target, tile_width_omega()));
    };
    let resized = (before.inner - shape.inner).abs() > f32::EPSILON;
    if still || resized || !target.is_finite() {
        return jump(slide);
    }
    if before.count != shape.count || before.columns != shape.columns {
        slide.aim(target, now);
    } else if (slide.target_value() - target).abs() > f32::EPSILON {
        return jump(slide);
    }
    let width = slide.value(now).min(fitting.max(0.0));
    let moving = slide.moving(now) && (width - target).abs() > 0.01;
    if moving {
        (
            slide,
            ShownWidth {
                width,
                moving: true,
            },
        )
    } else {
        jump(slide)
    }
}

pub fn shown_width(
    window: &str,
    profile: &str,
    shape: GridShape,
    target: f32,
    fitting: f32,
) -> ShownWidth {
    let now = crate::sidebar::motion_clock::now();
    let still = crate::sidebar::motion_clock::still();
    WIDTHS.with(|cell| {
        let mut windows = cell.borrow_mut();
        let previous = windows
            .get(window)
            .and_then(|profiles| profiles.get(profile))
            .map(|kept| (kept.shape, kept.slide));
        let (slide, shown) = step(previous, shape, target, fitting, still, now);
        let kept = TileWidth { shape, slide };
        match windows.get_mut(window) {
            Some(profiles) => match profiles.get_mut(profile) {
                Some(entry) => *entry = kept,
                None => {
                    profiles.insert(profile.to_owned(), kept);
                }
            },
            None => {
                windows.insert(
                    window.to_owned(),
                    HashMap::from([(profile.to_owned(), kept)]),
                );
            }
        }
        shown
    })
}

pub fn moving(window: &str) -> bool {
    let now = crate::sidebar::motion_clock::now();
    WIDTHS.with(|cell| {
        cell.borrow()
            .get(window)
            .is_some_and(|profiles| profiles.values().any(|kept| kept.slide.moving(now)))
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn shape(count: usize, inner: f32, columns: usize) -> GridShape {
        GridShape {
            count,
            inner,
            columns,
        }
    }

    fn rest(value: f32, at: Instant) -> Slide {
        Slide {
            from: value,
            to: value,
            since: at,
            omega: tile_width_omega(),
        }
    }

    #[test]
    fn the_first_frame_shows_the_target_at_rest() {
        let now = Instant::now();
        let (_, shown) = step(None, shape(3, 212.0, 3), 65.0, 65.0, false, now);
        assert_eq!(shown, ShownWidth::at_rest(65.0));
    }

    #[test]
    fn removing_a_tile_grows_the_others_smoothly_and_settles() {
        let start = Instant::now();
        let before = (shape(4, 212.0, 4), rest(47.0, start));
        let (slide, first) = step(Some(before), shape(3, 212.0, 3), 65.33, 65.33, false, start);
        assert!(first.moving);
        assert!((first.width - 47.0).abs() < 0.01);
        let later = start + Duration::from_millis(100);
        let (slide, middle) = step(
            Some((shape(3, 212.0, 3), slide)),
            shape(3, 212.0, 3),
            65.33,
            65.33,
            false,
            later,
        );
        assert!(middle.moving && middle.width > 47.0 && middle.width < 65.33);
        let done = later + Duration::from_secs(2);
        let (_, end) = step(
            Some((shape(3, 212.0, 3), slide)),
            shape(3, 212.0, 3),
            65.33,
            65.33,
            false,
            done,
        );
        assert_eq!(end, ShownWidth::at_rest(65.33));
    }

    #[test]
    fn the_width_never_overshoots_its_target() {
        let start = Instant::now();
        let mut kept = (shape(4, 212.0, 4), rest(47.0, start));
        for frame in 0..120 {
            let now = start + Duration::from_micros(8_333 * frame);
            let (slide, shown) = step(Some(kept), shape(3, 212.0, 3), 65.0, 65.0, false, now);
            assert!(shown.width <= 65.0 + 1e-3, "frame {frame}: {}", shown.width);
            kept = (shape(3, 212.0, 3), slide);
        }
    }

    #[test]
    fn a_new_tile_never_pushes_the_row_past_the_grid() {
        let start = Instant::now();
        let before = (shape(3, 212.0, 3), rest(65.33, start));
        let (_, shown) = step(Some(before), shape(4, 212.0, 4), 47.0, 47.0, false, start);
        assert!(shown.width <= 47.0);
    }

    #[test]
    fn resizing_the_sidebar_follows_the_pointer_at_once() {
        let start = Instant::now();
        let before = (shape(3, 212.0, 3), rest(65.33, start));
        let (_, shown) = step(Some(before), shape(3, 240.0, 3), 74.67, 74.67, false, start);
        assert_eq!(shown, ShownWidth::at_rest(74.67));
    }

    #[test]
    fn a_resize_during_a_change_lands_on_the_new_width() {
        let start = Instant::now();
        let before = (shape(4, 212.0, 4), rest(47.0, start));
        let (slide, _) = step(Some(before), shape(3, 212.0, 3), 65.33, 65.33, false, start);
        let (_, shown) = step(
            Some((shape(3, 212.0, 3), slide)),
            shape(3, 230.0, 3),
            71.33,
            71.33,
            false,
            start + Duration::from_millis(30),
        );
        assert_eq!(shown, ShownWidth::at_rest(71.33));
    }

    #[test]
    fn reduce_motion_jumps_to_the_new_width() {
        let start = Instant::now();
        let before = (shape(4, 212.0, 4), rest(47.0, start));
        let (_, shown) = step(Some(before), shape(3, 212.0, 3), 65.33, 65.33, true, start);
        assert_eq!(shown, ShownWidth::at_rest(65.33));
    }

    #[test]
    fn closing_a_window_forgets_its_widths() {
        let shape = shape(2, 212.0, 2);
        shown_width("tile-width-w", "p", shape, 102.0, 102.0);
        let kept = || crate::window::forget::kept_named("tile-width-w", "tile_width::WIDTHS");
        assert_eq!(kept(), 1);
        crate::window::forget::forget_registered("tile-width-w");
        assert_eq!(kept(), 0);
    }
}
