use ardia_state::tabs::Tab;
use ardia_theme::{FaviconLift, dusk};
use gpui::{AnyElement, Hsla};

use crate::look::{Look, Palette};
use crate::primitives::favicon::{Favicon, render_favicon, white_glyph};
use crate::primitives::icons::Icon;

pub(crate) fn bookmark_mark(stock: Icon) -> Icon {
    let star = match stock {
        Icon::BookmarkFill => Icon::StarFill,
        _ => Icon::Star,
    };
    dusk::pick(star, stock)
}

pub(crate) fn field_fill(p: &Palette) -> (Hsla, Hsla) {
    let lifted = Hsla {
        a: (p.url_pill.a * 1.45).min(1.),
        ..p.url_pill
    };
    dusk::pick((p.url_pill, lifted), (p.pinned_resting, p.tab_hover))
}

pub(crate) fn tile_icon_side(look: &Look) -> f32 {
    look.icon_points(dusk::pick(dusk::PINNED_ICON, 16.))
}

pub(crate) fn white_favicon(
    lift: &FaviconLift,
    favicon: &Favicon,
    side: f32,
    custom_icon: bool,
) -> Option<AnyElement> {
    lift.chip
        .filter(|chip| !custom_icon && dusk::enabled() && chip.r > 0.5)
        .and_then(|_| white_glyph(favicon, side))
}

pub(crate) fn lifted_parts(
    lift: &FaviconLift,
    favicon: &Favicon,
    side: f32,
    tab: &Tab,
    p: &Palette,
) -> (Option<AnyElement>, AnyElement) {
    match white_favicon(lift, favicon, side, tab.custom_icon.is_some()) {
        Some(white) => (None, white),
        None => (
            super::row_look::favicon_chip(lift, side),
            render_favicon(favicon, side, p),
        ),
    }
}

pub(crate) fn lifted_favicon(
    lift: &FaviconLift,
    favicon: &Favicon,
    side: f32,
    tab: &Tab,
    p: &Palette,
) -> impl Iterator<Item = AnyElement> {
    let (chip, glyph) = lifted_parts(lift, favicon, side, tab, p);
    chip.into_iter().chain([glyph])
}

pub(crate) fn panel_favicon(
    favicon: &Favicon,
    side: f32,
    custom_icon: bool,
    p: &Palette,
) -> AnyElement {
    let white = || {
        let panel = gpui::Rgba::from(p.theme_panel);
        let surface = ardia_theme::RgbaColor::new(panel.r, panel.g, panel.b, 1.);
        let lift = super::row_look::favicon_lift_on(p, favicon, [surface; 2]);
        white_favicon(&lift, favicon, side, custom_icon)
    };
    dusk::enabled()
        .then(white)
        .flatten()
        .unwrap_or_else(|| render_favicon(favicon, side, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_theme::RgbaColor;

    fn plated(chip: u32) -> FaviconLift {
        FaviconLift {
            chip: Some(RgbaColor::hex(chip)),
            faded_opacity: 1.,
        }
    }

    #[test]
    fn only_dusk_swaps_a_light_plate_for_a_white_icon() {
        let dark_mark = image::RgbaImage::from_pixel(8, 8, image::Rgba([20, 20, 20, 255]));
        let favicon = Favicon::Image(std::sync::Arc::new(gpui::RenderImage::new([
            image::Frame::new(dark_mark),
        ])));
        let white = |lift: &FaviconLift, custom| white_favicon(lift, &favicon, 16., custom);
        assert!(white(&plated(0xffffff), false).is_none());
        dusk::with_enabled(|| {
            assert!(white(&plated(0xffffff), false).is_some());
            assert!(white(&plated(0xffffff), true).is_none());
            assert!(white(&plated(0x101010), false).is_none());
            assert!(white(&FaviconLift::faded(1.), false).is_none());
        });
    }
}
