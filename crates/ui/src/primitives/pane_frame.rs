use crate::window::layout::{ChromeLayout, Rect};

#[derive(Clone, Copy)]
pub struct PaneFrame {
    pub viewport: [f32; 2],
    pub toolbar: f32,
    pub framed: bool,
    layout: ChromeLayout,
}

impl PaneFrame {
    pub fn new(layout: &ChromeLayout) -> Self {
        Self {
            viewport: [layout.width, layout.height],
            toolbar: layout.toolbar.max(0.0),
            framed: layout.frame.inset > 0.0,
            layout: *layout,
        }
    }

    pub fn corners(self, area: Rect, rect: Rect, outset: f32) -> gpui::Corners<f32> {
        let in_window = Rect::new(area.x + rect.x, area.y + rect.y, rect.w, rect.h);
        let card = self.layout.card;
        let in_card = self.layout.corners_in_card(Rect {
            x: in_window.x - card.x,
            y: in_window.y - card.y,
            ..rect
        });
        if self.framed {
            return in_card.map(|radius| if *radius > 0.0 { *radius + outset } else { 0.0 });
        }
        let edges = self.layout.window_edge_corners;
        let touches = |a: f32, b: f32| (a - b).abs() < 0.5;
        let left = touches(in_window.x, 0.0);
        let top = touches(in_window.y, 0.0);
        let right = touches(in_window.x + in_window.w, self.viewport[0]);
        let bottom = touches(in_window.y + in_window.h, self.viewport[1]);
        let at = |a: bool, b: bool, radius: f32| if a && b { radius.max(0.0) } else { 0.0 };
        let corners = gpui::Corners {
            top_left: at(left, top, edges.top_left),
            top_right: at(right, top, edges.top_right),
            bottom_left: at(left, bottom, edges.bottom_left),
            bottom_right: at(right, bottom, edges.bottom_right),
        };
        gpui::Corners {
            top_left: corners.top_left.max(in_card.top_left),
            top_right: corners.top_right.max(in_card.top_right),
            bottom_left: corners.bottom_left.max(in_card.bottom_left),
            bottom_right: corners.bottom_right.max(in_card.bottom_right),
        }
    }
}

pub fn pane_card_in_page(rect: Rect, toolbar: f32) -> Rect {
    if rect.y <= 0.5 {
        Rect::new(rect.x, -toolbar, rect.w, rect.bottom() + toolbar)
    } else {
        rect
    }
}

pub fn pane_corners(
    ring: Rect,
    window: [f32; 2],
    window_edge_radius: f32,
    framed: bool,
    radius: f32,
    outset: f32,
) -> gpui::Corners<f32> {
    if framed {
        let r = if radius > 0.0 { radius + outset } else { 0.0 };
        return gpui::Corners {
            top_left: r,
            top_right: r,
            bottom_left: r,
            bottom_right: r,
        };
    }
    let r = window_edge_radius.max(0.0);
    let touches = |a: f32, b: f32| (a - b).abs() < 0.5;
    let left = touches(ring.x, 0.0);
    let top = touches(ring.y, 0.0);
    let right = touches(ring.x + ring.w, window[0]);
    let bottom = touches(ring.y + ring.h, window[1]);
    let at = |a: bool, b: bool| if a && b { r } else { 0.0 };
    gpui::Corners {
        top_left: at(left, top),
        top_right: at(right, top),
        bottom_left: at(left, bottom),
        bottom_right: at(right, bottom),
    }
}
