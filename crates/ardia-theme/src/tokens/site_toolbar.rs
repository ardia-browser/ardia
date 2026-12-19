use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteToolbarRoles {
    pub text: RgbaColor,
    pub secondary: RgbaColor,
    pub icon: RgbaColor,
    pub icon_disabled: RgbaColor,
    pub hover: RgbaColor,
    pub pressed: RgbaColor,
    pub pill: RgbaColor,
    pub divider: RgbaColor,
}

pub const SITE_TOOLBAR_ON_LIGHT: SiteToolbarRoles = SiteToolbarRoles {
    text: black(0.8),
    secondary: black(0.55),
    icon: black(0.8),
    icon_disabled: black(0.4),
    hover: black(0.05),
    pressed: black(0.1),
    pill: black(0.05),
    divider: black(0.05),
};

pub const SITE_TOOLBAR_ON_DARK: SiteToolbarRoles = SiteToolbarRoles {
    text: white(0.8),
    secondary: white(0.5),
    icon: white(0.8),
    icon_disabled: white(0.4),
    hover: white(0.1),
    pressed: white(0.15),
    pill: white(0.1),
    divider: white(0.1),
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteInkAlphas {
    pub primary: f32,
    pub secondary: f32,
    pub disabled: f32,
    pub hover: f32,
    pub pressed: f32,
    pub divider: f32,
}

pub const SITE_TINTED_ALPHAS: SiteInkAlphas = SiteInkAlphas {
    primary: 0.7,
    secondary: 0.25,
    disabled: 0.35,
    hover: 0.5,
    pressed: 0.75,
    divider: 0.3,
};

pub const SITE_TINTED_LIGHTNESS: std::ops::RangeInclusive<f32> = 0.05..=0.97;
pub const SITE_INK_LIGHTNESS_SHIFT: f32 = 0.75;
pub const SITE_EDGE_LIGHTNESS_SHIFT: f32 = 0.1;
pub const SITE_DARK_CONTRAST_HEADROOM: f32 = 10.5;
pub const SITE_SECONDARY_CONTRAST: f32 = 4.5;
pub const SITE_SECONDARY_BELOW_PRIMARY: f32 = 0.1;

fn site_secondary(ink: RgbaColor, site: RgbaColor, alphas: SiteInkAlphas) -> RgbaColor {
    let most = alphas.primary - SITE_SECONDARY_BELOW_PRIMARY;
    (0..=32)
        .map(|step| {
            ink.with_alpha(alphas.secondary + (most - alphas.secondary) * step as f32 / 32.0)
        })
        .find(|shown| shown.over(site).contrast_ratio(site) >= SITE_SECONDARY_CONTRAST)
        .unwrap_or(ink.with_alpha(most))
}

pub fn site_toolbar_is_dark(site_color: RgbaColor) -> bool {
    let site = site_color.opaque();
    site.contrast_ratio(RgbaColor::WHITE) + SITE_DARK_CONTRAST_HEADROOM
        >= site.contrast_ratio(RgbaColor::BLACK)
}

pub fn site_toolbar_roles(site_color: RgbaColor) -> SiteToolbarRoles {
    let site = site_color.opaque();
    let dark = site_toolbar_is_dark(site);
    if !SITE_TINTED_LIGHTNESS.contains(&site.to_hsl().l) {
        return if dark {
            SITE_TOOLBAR_ON_DARK
        } else {
            SITE_TOOLBAR_ON_LIGHT
        };
    }
    let toward_ink = if dark { 1.0 } else { -1.0 };
    let ink = site.lightened(toward_ink * SITE_INK_LIGHTNESS_SHIFT);
    let edge = site.lightened(toward_ink * SITE_EDGE_LIGHTNESS_SHIFT);
    let alphas = SITE_TINTED_ALPHAS;
    SiteToolbarRoles {
        text: ink.with_alpha(alphas.primary),
        secondary: site_secondary(ink, site, alphas),
        icon: ink.with_alpha(alphas.primary),
        icon_disabled: ink.with_alpha(alphas.disabled),
        hover: edge.with_alpha(alphas.hover),
        pressed: edge.with_alpha(alphas.pressed),
        pill: edge.with_alpha(alphas.hover),
        divider: edge.with_alpha(alphas.divider),
    }
}
