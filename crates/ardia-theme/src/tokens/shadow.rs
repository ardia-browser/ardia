use super::{DARK, LIGHT, ShadowLevel};

const fn panel_share(share: f32, radius: f32, offset: [f32; 2]) -> ShadowLevel {
    ShadowLevel {
        opacity_dark: DARK.panel_shadow_opacity * share,
        opacity_light: LIGHT.panel_shadow_opacity * share,
        radius,
        offset,
    }
}

const fn level(opacity_dark: f32, opacity_light: f32, radius: f32, y: f32) -> ShadowLevel {
    ShadowLevel {
        opacity_dark,
        opacity_light,
        radius,
        offset: [0.0, y],
    }
}

const DIALOG_SHARE: f32 = 1.0;
const SHEET_SHARE: f32 = 1.0;
const PEEK_SHARE: f32 = 1.0;

pub const POPOVER: ShadowLevel = level(0.45, 0.16, 18.0, 8.0);
pub const DIALOG: ShadowLevel = panel_share(DIALOG_SHARE, 24.0, [0.0, 10.0]);
pub const SHEET: ShadowLevel = DIALOG;
pub const PEEK: ShadowLevel = panel_share(PEEK_SHARE, 20.0, [0.0, 6.0]);
pub const FLOATING_SIDEBAR: ShadowLevel = panel_share(1.0, 20.0, [0.0, 6.0]);
pub const HUD: ShadowLevel = level(0.3, 0.1, 12.0, 2.0);
pub const CONTACT: ShadowLevel = level(0.15, 0.08, 4.0, 1.0);
pub const TILE_GLOW: ShadowLevel = level(0.15, 0.12, 3.0, 0.5);
pub const RESTING_LIFT: [ShadowLevel; 2] =
    [level(0.08, 0.08, 2.0, 0.5), level(0.04, 0.04, 1.0, 2.0)];

fn live_share(share: f32, level: ShadowLevel) -> ShadowLevel {
    ShadowLevel {
        opacity_dark: crate::theme_file::panel_shadow_opacity(true) * share,
        opacity_light: crate::theme_file::panel_shadow_opacity(false) * share,
        ..level
    }
}

pub fn dialog() -> ShadowLevel {
    live_share(DIALOG_SHARE, DIALOG)
}

pub fn sheet() -> ShadowLevel {
    live_share(SHEET_SHARE, SHEET)
}

pub fn peek() -> ShadowLevel {
    live_share(PEEK_SHARE, PEEK)
}
