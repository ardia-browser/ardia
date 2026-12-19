use super::*;

pub fn peek_inset_share() -> f32 {
    ardia_theme::theme_look::metric(ardia_theme::theme_look::Metric::PeekInset)
        .unwrap_or(INSET_FRACTION)
}

pub fn peek_card_radius() -> f32 {
    ardia_theme::layout::link_peek::radius().unwrap_or_else(small_window_radius)
}

pub fn peek_card_shadow(rest: (f32, f32, f32)) -> (f32, f32, f32) {
    ardia_theme::layout::link_peek::shadow().map_or(rest, |s| (s.opacity, s.y, s.blur))
}

pub fn peek_insets(width: f32, height: f32) -> [f32; 2] {
    let share = peek_inset_share();
    ardia_theme::layout::link_peek::inset_or([
        MIN_INSET.max((width * share).round()),
        MIN_INSET.max((height * share).round()),
    ])
}

pub fn peek_scrim(dark: bool) -> Hsla {
    crate::primitives::controls::overlay_roles(dark)
        .peek_scrim
        .unwrap_or_else(|| {
            hsla(ardia_theme::tokens::SHADE).opacity(if dark { SCRIM_DARK } else { SCRIM_LIGHT })
        })
}
