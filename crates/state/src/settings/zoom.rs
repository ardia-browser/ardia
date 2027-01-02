use super::Settings;

pub const DEFAULT_PAGE_ZOOM_STOPS: [(u16, f64); 11] = [
    (50, 0.5),
    (67, 2.0 / 3.0),
    (75, 0.75),
    (80, 0.8),
    (90, 0.9),
    (100, 1.0),
    (110, 1.1),
    (125, 1.25),
    (150, 1.5),
    (175, 1.75),
    (200, 2.0),
];

impl Settings {
    pub fn page_zoom(&self) -> f64 {
        page_zoom_stop(self.default_page_zoom).unwrap_or(1.0)
    }

    pub fn page_zoom_percent(&self) -> u16 {
        let factor = self.page_zoom();
        DEFAULT_PAGE_ZOOM_STOPS
            .iter()
            .find(|(_, stop)| stop.to_bits() == factor.to_bits())
            .map_or(100, |(percent, _)| *percent)
    }
}

pub fn valid_default_page_zoom(v: &f64) -> bool {
    page_zoom_stop(*v).is_some()
}

fn page_zoom_stop(v: f64) -> Option<f64> {
    if !v.is_finite() {
        return None;
    }
    DEFAULT_PAGE_ZOOM_STOPS
        .iter()
        .find(|(percent, _)| (f64::from(*percent) / 100.0).to_bits() == v.to_bits())
        .map(|(_, factor)| *factor)
}
