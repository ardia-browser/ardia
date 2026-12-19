use super::*;

pub(super) fn card_frame(inset: f32, window_radius: f32) -> PageFrame {
    let frame = PageFrame::concentric(inset, window_radius);
    match ardia_theme::theme_look::page_card_radius() {
        Some(radius) if frame.inset > 0.0 => PageFrame::with_radius(frame.inset, radius),
        _ => frame,
    }
}

pub(super) fn window_controls_x_max() -> f32 {
    let traffic_lights =
        2.0 * lights::SPACING + crate::primitives::theme_bridge::TRAFFIC_LIGHT_BUTTON / 2.0;
    let caption_buttons = 3.0 * crate::window::caption_buttons::PITCH
        - crate::window::caption_buttons::LEAD
        + crate::window::caption_buttons::BUTTON / 2.0;
    let toggle_left =
        ardia_theme::theme_look::metric(ardia_theme::theme_look::Metric::HeaderToggleX)
            .unwrap_or(crate::sidebar::header::TOOLS_TOGGLE_X)
            - crate::sidebar::header::TOOLS_PLATE / 2.0;
    toggle_left.min(crate::sidebar::header::INDICATOR_X) - traffic_lights.max(caption_buttons)
}

pub(super) fn sidebar_lights_center(arc: bool, inset: f32, compact: bool) -> [f32; 2] {
    let [x, y] = if arc {
        lights::ARC_CENTER
    } else {
        lights::center(inset, compact)
    };
    [themed_controls_x(x), y]
}

fn themed_controls_x(stock: f32) -> f32 {
    ardia_theme::theme_look::window_controls_x()
        .map_or(stock, |themed| themed.min(window_controls_x_max()))
}

pub fn opening_lights_center(layout: EffectiveLayout, inset: f32, compact: bool) -> [f32; 2] {
    let [x, y] = lights::center(inset, compact);
    if layout == EffectiveLayout::TopStrip {
        [x, y]
    } else {
        [themed_controls_x(x), y]
    }
}
