use gpui::{
    AnyElement, Background, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient,
};

use super::{PANE_SYMBOL, PANE_TILE, SettingsWindowView, TITLEBAR};
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::look::Palette;
use crate::primitives::theme_bridge::hsla;
use crate::primitives::tokens::{radius, space};
use crate::scale::px;
use crate::settings::rows::Pane;
use crate::window::caption_buttons::{WindowFrame, platform, trailing_corner};

fn quiet(p: &Palette) -> bool {
    p.dark && ardia_theme::dusk::enabled()
}

pub(super) fn ground(p: &Palette) -> Background {
    if quiet(p) {
        let [top, bottom] = ardia_theme::dusk::GROUND;
        linear_gradient(
            180.,
            linear_color_stop(hsla(top), 0.35),
            linear_color_stop(hsla(bottom), 1.),
        )
    } else {
        p.canvas().blend(p.group_fill).into()
    }
}

pub(super) fn preview_ground(theme: &ardia_theme::Theme) -> gpui::Hsla {
    let plain = theme.dark() && theme.custom.is_none() && ardia_theme::dusk::enabled();
    hsla(if plain {
        ardia_theme::dusk::GROUND[1]
    } else {
        theme.window_tint[0]
    })
}

pub(super) fn title_ground(p: &Palette) -> Option<AnyElement> {
    let canvas = p.canvas();
    quiet(p).then(|| {
        div()
            .absolute()
            .inset_0()
            .bg(linear_gradient(
                180.,
                linear_color_stop(canvas, 0.8),
                linear_color_stop(canvas.opacity(0.), 1.),
            ))
            .into_any_element()
    })
}

pub(super) fn pane_icon(view: &SettingsWindowView, pane: Pane, selected: bool) -> AnyElement {
    let p = &view.look.p;
    let tile = div()
        .flex_none()
        .size(px(PANE_TILE))
        .rounded(px(radius::badge()))
        .flex()
        .items_center()
        .justify_center();
    let glyph =
        |size, weight, color| symbol(&*view.host, pane.symbol(), size, PANE_TILE, weight, color);
    if quiet(p) {
        let ink = if selected { p.text } else { p.icon };
        return tile
            .child(glyph(
                ardia_theme::dusk::SETTINGS_SYMBOL,
                SymbolWeight::Regular,
                ink,
            ))
            .into_any_element();
    }
    let white = hsla(ardia_theme::RgbaColor::WHITE);
    tile.bg(hsla(pane.tint().spec().swatch))
        .child(glyph(PANE_SYMBOL, SymbolWeight::Semibold, white))
        .into_any_element()
}

pub(super) fn title_inset() -> f32 {
    (TITLEBAR * 2.).max(trailing_corner::utility_width(platform(), WindowFrame::OWN) + space::M)
}
