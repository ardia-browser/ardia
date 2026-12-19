use super::*;

fn arrow_over_buttons() -> bool {
    ardia_theme::theme_look::layout_options().cursor
        == ardia_theme::theme_look::ControlCursor::Arrow
}

pub fn shown_cursor(style: gpui::CursorStyle) -> gpui::CursorStyle {
    if style == gpui::CursorStyle::PointingHand && arrow_over_buttons() {
        gpui::CursorStyle::Arrow
    } else {
        style
    }
}

pub fn focus_ring_color(p: &Palette) -> Hsla {
    overlay_roles(p.surface_dark)
        .focus_ring
        .unwrap_or_else(|| p.form_accent.opacity(FOCUS_RING_ALPHA))
}

pub(crate) fn focus_ring_for(p: &Palette, corner: f32, link: bool) -> Div {
    ring_around(focus_ring_color(p), corner, link)
}

pub(crate) fn focus_ring(accent: Hsla, corner: f32, link: bool) -> Div {
    ring_around(accent.opacity(FOCUS_RING_ALPHA), corner, link)
}

fn ring_around(ring: Hsla, corner: f32, link: bool) -> Div {
    let outset = if link { 0.0 } else { FOCUS_RING_WIDTH };
    div()
        .debug_selector(|| "focus-ring".into())
        .absolute()
        .top(px(-outset))
        .left(px(-outset))
        .right(px(-outset))
        .bottom(px(-outset))
        .rounded(px(corner + outset))
        .border(px(FOCUS_RING_WIDTH))
        .border_color(ring)
}
