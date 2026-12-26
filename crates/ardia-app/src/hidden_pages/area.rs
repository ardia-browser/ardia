use std::time::{Duration, Instant};

use ardia_engine::{EngineTabId, EngineWindowId, Rect};
use gpui::{PaintNativeView, ScaledPixels, bounds, point, size};

pub(crate) const SETTLES_AFTER: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Measured {
    pub width: f64,
    pub height: f64,
    pub width_dip: f64,
    pub height_dip: f64,
}

impl Measured {
    pub(crate) fn new(area: Rect, scale: f64) -> Option<Self> {
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        let device = |length: f64| ScaledPixels(length as f32);
        let dips = PaintNativeView::logical_rect(
            bounds(
                point(device(area.x), device(area.y)),
                size(device(area.width), device(area.height)),
            ),
            scale as f32,
        )?
        .size;
        let measured = Self {
            width: area.width,
            height: area.height,
            width_dip: f64::from(dips.width),
            height_dip: f64::from(dips.height),
        };
        [
            measured.width,
            measured.height,
            measured.width_dip,
            measured.height_dip,
        ]
        .into_iter()
        .all(|side| side.is_finite() && side >= 1.0)
        .then_some(measured)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Told {
    window: EngineWindowId,
    area: Measured,
    keep: Vec<EngineTabId>,
}

#[derive(Debug)]
pub(crate) struct PageArea {
    area: Measured,
    changed_at: Instant,
    told: Option<Told>,
    pub waiting: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Next {
    Tell(Measured),
    Wait(Duration),
    Settled,
}

impl PageArea {
    pub(crate) fn new(area: Measured, now: Instant) -> Self {
        Self {
            area,
            changed_at: now,
            told: None,
            waiting: false,
        }
    }

    pub(crate) fn measure(&mut self, area: Measured, now: Instant) -> bool {
        let changed = self.area != area;
        if changed {
            self.area = area;
            self.changed_at = now;
        }
        changed
    }

    pub(crate) fn next(&self, window: EngineWindowId, keep: &[EngineTabId], now: Instant) -> Next {
        let Some(told) = self.told.as_ref().filter(|told| told.window == window) else {
            return Next::Tell(self.area);
        };
        if told.area != self.area {
            let still = now.saturating_duration_since(self.changed_at);
            if still < SETTLES_AFTER {
                return Next::Wait(SETTLES_AFTER - still);
            }
        } else if told.keep == keep {
            return Next::Settled;
        }
        Next::Tell(self.area)
    }

    pub(crate) fn told(&mut self, window: EngineWindowId, area: Measured, keep: Vec<EngineTabId>) {
        self.told = Some(Told { window, area, keep });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64) -> EngineWindowId {
        EngineWindowId::from_raw(id).unwrap()
    }

    fn sized(width: f64) -> Measured {
        Measured::new(Rect::new(0.0, 0.0, width, 700.0), 1.0).unwrap()
    }

    #[test]
    fn a_window_edge_dragged_for_seconds_is_told_once_after_it_rests() {
        let start = Instant::now();
        let mut area = PageArea::new(sized(900.0), start);
        assert_eq!(area.next(window(1), &[], start), Next::Tell(sized(900.0)));
        area.told(window(1), sized(900.0), Vec::new());
        let mut now = start;
        for step in 1..200u32 {
            now = start + Duration::from_millis(16) * step;
            assert!(area.measure(sized(900.0 + f64::from(step)), now));
            assert_eq!(area.next(window(1), &[], now), Next::Wait(SETTLES_AFTER));
        }
        assert!(!area.measure(sized(1099.0), now + Duration::from_millis(100)));
        assert_eq!(
            area.next(window(1), &[], now + Duration::from_millis(100)),
            Next::Wait(Duration::from_millis(50))
        );
        now += SETTLES_AFTER;
        assert_eq!(area.next(window(1), &[], now), Next::Tell(sized(1099.0)));
        area.told(window(1), sized(1099.0), Vec::new());
        assert_eq!(area.next(window(1), &[], now), Next::Settled);
    }

    #[test]
    fn an_edge_that_comes_back_and_a_page_it_already_knows_are_not_told_again() {
        let start = Instant::now();
        let mut area = PageArea::new(sized(900.0), start);
        area.told(window(1), sized(900.0), Vec::new());
        area.measure(sized(950.0), start);
        area.measure(sized(900.0), start);
        assert_eq!(area.next(window(1), &[], start), Next::Settled);
    }

    #[test]
    fn a_new_scale_a_new_engine_window_and_other_kept_tabs_are_told() {
        let start = Instant::now();
        let later = start + SETTLES_AFTER;
        let tab = EngineTabId::from_raw(7).unwrap();
        let mut area = PageArea::new(sized(900.0), start);
        area.told(window(1), sized(900.0), Vec::new());
        assert_eq!(area.next(window(2), &[], start), Next::Tell(sized(900.0)));
        assert_eq!(
            area.next(window(1), &[tab], start),
            Next::Tell(sized(900.0))
        );
        let doubled = Measured::new(Rect::new(0.0, 0.0, 900.0, 700.0), 2.0).unwrap();
        area.measure(doubled, start);
        assert_eq!(area.next(window(1), &[], later), Next::Tell(doubled));
    }

    #[test]
    fn an_area_that_is_not_drawn_is_never_taken() {
        for (width, height, scale) in [
            (0.0, 700.0, 1.0),
            (900.0, 0.5, 1.0),
            (f64::NAN, 700.0, 1.0),
            (900.0, f64::INFINITY, 1.0),
            (900.0, 700.0, 0.0),
            (900.0, 700.0, f64::NAN),
        ] {
            let area = Rect::new(0.0, 0.0, width, height);
            assert_eq!(Measured::new(area, scale), None);
        }
    }

    #[test]
    fn dips_round_each_edge_like_the_page_the_app_places() {
        let area = Measured::new(Rect::new(253.0, 45.0, 1398.0, 941.0), 1.25).unwrap();
        assert_eq!((area.width, area.height), (1398.0, 941.0));
        assert_eq!((area.width_dip, area.height_dip), (1119.0, 753.0));
    }
}
