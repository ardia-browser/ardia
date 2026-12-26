use std::time::Duration;

use super::PaneOverlays;
use crate::scale::px;
use crate::window::layout::Rect;

pub const STATUS_HEIGHT: f32 = 22.0;
pub const STATUS_MIN_WIDTH: f32 = 160.0;
pub const STATUS_FLIP_BAND: f64 = 48.0;
pub const STATUS_SHOW: Duration = crate::primitives::tokens::duration::FAST;
pub const STATUS_HIDE: Duration = crate::primitives::tokens::duration::SLOW;
pub const STATUS_HIDE_DEBOUNCE: Duration = Duration::from_millis(180);

pub fn status_at_top(from_bottom: Option<f64>) -> bool {
    from_bottom.is_some_and(|distance| distance < STATUS_FLIP_BAND)
}

impl PaneOverlays {
    pub(in crate::window) fn move_status(
        &mut self,
        pane: Rect,
        position: gpui::Point<gpui::Pixels>,
    ) -> bool {
        let (x, y) = crate::scale::logical_point(position);
        if !pane.contains(x, y) {
            return false;
        }
        let distance = f32::from(px(pane.bottom()) - position.y);
        let at_top = status_at_top(Some(f64::from(distance)));
        if self.status.at_top == at_top {
            return false;
        }
        self.status.at_top = at_top;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_crossing_the_band_inside_the_pane_moves_the_status() {
        crate::scale::for_each_test_scale(|_| {
            let mut overlays = PaneOverlays::default();
            let pane = Rect::new(100., 50., 400., 300.);
            let at = |x, distance| gpui::point(px(x), px(pane.bottom()) - gpui::px(distance));
            assert!(!overlays.move_status(pane, at(80., 18.)));
            assert!(!overlays.move_status(pane, at(120., 48.)));
            assert!(overlays.move_status(pane, at(120., 47.)));
            assert!(!overlays.move_status(pane, at(120., 18.)));
            assert!(!overlays.move_status(pane, at(520., 64.)));
            assert!(overlays.move_status(pane, at(120., 64.)));
        });
    }
}
