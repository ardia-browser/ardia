use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostShadow {
    pub color: Hsla,
    pub blur: f32,
    pub y: f32,
}

pub fn stock_ghost_shadow(dark: bool) -> GhostShadow {
    let (dark_alpha, light_alpha, blur, y) = DRAG_GHOST_SHADOW;
    GhostShadow {
        color: Hsla::black().opacity(if dark { dark_alpha } else { light_alpha }),
        blur,
        y,
    }
}

pub fn themed_ghost_shadow(
    stock: GhostShadow,
    color: Option<Hsla>,
    blur: Option<f32>,
) -> GhostShadow {
    GhostShadow {
        color: color.unwrap_or(stock.color),
        blur: blur.map_or(stock.blur, |b| b.max(0.0)),
        y: stock.y,
    }
}

pub fn ghost_shadow(dark: bool) -> GhostShadow {
    let roles = crate::primitives::controls::overlay_roles(dark);
    themed_ghost_shadow(
        stock_ghost_shadow(dark),
        roles.drag_shadow,
        roles.drag_shadow_blur,
    )
}

pub fn ghost_clip_room() -> f32 {
    let widest = ghost_shadow(false).blur.max(ghost_shadow(true).blur);
    GHOST_CLIP_ROOM.max(widest * 3.0 + DRAG_GHOST_SHADOW.3 * 2.0)
}
