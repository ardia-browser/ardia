use ardia_state::model::Frame;
use ardia_state::window_fit::under_pointer;
use gpui::{App, Window, WindowBounds};

use crate::window::saved_frame::{connected, scale_of};

const TORN_OFF_GRAB: (f64, f64) = (90.0, 70.0);

pub(super) fn torn_off_place(from: Frame, at: (f32, f32), window: &Window, cx: &App) -> Frame {
    torn_off_under_pointer(from, at, window, cx)
        .unwrap_or_else(|| torn_off_frame(from, at, crate::scale::current()))
}

fn torn_off_under_pointer(from: Frame, at: (f32, f32), window: &Window, cx: &App) -> Option<Frame> {
    let was = scale_of(window, cx)?;
    let interface = f64::from(crate::scale::current());
    let source = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => bounds,
        _ => window.bounds(),
    };
    let origin = [source.origin.x, source.origin.y].map(|start| f32::from(start).into());
    let at = [at.0, at.1].map(|along| f64::from(along) * interface);
    let grab = [TORN_OFF_GRAB.0, TORN_OFF_GRAB.1].map(|along| along * interface);
    let displays: Vec<_> = connected(cx).map(|(_, display)| display).collect();
    let ([x, y], now) = under_pointer(origin, was, at, grab, &displays)?;
    Some(Frame::new(x.round(), y.round(), from.width, from.height).at_scale(Some(now)))
}

fn torn_off_frame(from: Frame, at: (f32, f32), scale: f32) -> Frame {
    let scale = f64::from(scale);
    let x = from.x + f64::from(at.0) * scale;
    let y = from.y + from.height - f64::from(at.1) * scale;
    Frame::new(
        (x - TORN_OFF_GRAB.0 * scale).round(),
        (y - from.height + TORN_OFF_GRAB.1 * scale).round(),
        from.width,
        from.height,
    )
    .at_scale(from.scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_dropped_outside_opens_a_window_whose_grab_offsets_are_root_points_at_the_scale() {
        let from = Frame::new(5000.0, 0.0, 1000.0, 800.0);
        assert_eq!(
            torn_off_frame(from, (700.0, 100.0), 1.5),
            Frame::new(
                5000.0 + 1050.0 - 135.0,
                800.0 - 150.0 - 800.0 + 105.0,
                1000.0,
                800.0
            )
        );
        assert_eq!(
            torn_off_frame(Frame::new(100.0, 200.0, 1000.0, 800.0), (40.0, 60.0), 1.0),
            Frame::new(50.0, 210.0, 1000.0, 800.0)
        );
    }
}
