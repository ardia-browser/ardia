use gpui::{Bounds, Pixels};

pub(super) fn window_top(bounds: Bounds<Pixels>, display_height: Option<f64>) -> f64 {
    match display_height {
        Some(height) => height - f64::from(bounds.origin.y.as_f32()),
        None => f64::from(bounds.size.height.as_f32()),
    }
}
