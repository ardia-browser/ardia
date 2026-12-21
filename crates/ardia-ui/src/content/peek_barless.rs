use ardia_state::settings::PeekButtons;
use ardia_state::tabs::{SecurityState, Tab};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::content::peek_motion::PeekFrame;
use crate::content::peek_overlay::{
    LEAST_SHOWN_OPACITY, NATIVE_CORNER_INSIDE_FILLET, fillet_outline, native_corner_inside_card,
};
use crate::little_ardia::small_chrome::{
    SMALL_BAR_BUTTON, SMALL_BUTTON_GLYPH, SMALL_WINDOW_RADIUS,
};
use crate::look::Palette;
use crate::primitives::a11y::Accessible;
use crate::primitives::icons::Icon;
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub fn has_bar(buttons: PeekButtons) -> bool {
    buttons == PeekButtons::Top
}

pub fn rest_top_radius(buttons: PeekButtons, radius: f32, inset: f32) -> f32 {
    if has_bar(buttons) {
        radius
    } else {
        crate::content::peek_motion::concentric_with_card(radius, inset)
    }
}

pub fn open_as_tab_tooltip(c: &Chrome, tab: &Tab) -> SharedString {
    let base = crate::content::find_bar::with_shortcut(
        "Open as Tab",
        crate::keybindings::hint(c.state, "openPeekAsTab").or_else(|| {
            Some(
                ardia_state::shortcuts::key_text("⌘O", ardia_state::shortcuts::Platform::current())
                    .into_owned(),
            )
        }),
    );
    let host = crate::content::toolbar::page_host_label(&tab.url);
    if has_bar(c.state.settings.peek_buttons) || host.is_empty() {
        base.into()
    } else {
        format!("{base} — {host}").into()
    }
}

pub fn is_insecure(tab: &Tab) -> bool {
    !tab.url.is_empty()
        && matches!(
            tab.live.security,
            SecurityState::Insecure | SecurityState::Dangerous
        )
}

pub fn insecure_badge(p: &Palette, scrim_shown: bool, page_above: bool) -> AnyElement {
    crate::primitives::controls::floating_plate(SMALL_BAR_BUTTON, p)
        .id("peek-insecure")
        .a11y(crate::primitives::a11y::Role::Group, "Not Secure")
        .tooltip(crate::primitives::controls::tooltip("Not Secure", p))
        .child(crate::primitives::icons::icon(
            Icon::LockWarning,
            SMALL_BUTTON_GLYPH,
            p.text_secondary,
        ))
        .when(scrim_shown && page_above, |this| {
            this.child(crate::content::web_slot::page_hole(SMALL_BAR_BUTTON / 2.0))
        })
        .into_any_element()
}

pub fn peek_native_hole(shown: &PeekFrame, gap: f32, bar: bool) -> gpui::Corners<gpui::Pixels> {
    let scale = shown.page.s.max(1e-3);
    let bottom = shown.bottom_radius / scale;
    let top = shown.top_radius / scale;
    let bottom_outside = shown.chrome_alpha >= LEAST_SHOWN_OPACITY
        && fillet_outline(bottom, gap / scale, SMALL_WINDOW_RADIUS / scale)
            .is_some_and(|outline| outline.is_empty());
    let top_outside = !bar
        && shown.chrome_alpha >= LEAST_SHOWN_OPACITY
        && fillet_outline(top, gap / scale, SMALL_WINDOW_RADIUS / scale)
            .is_some_and(|outline| outline.is_empty());
    if !bottom_outside && !top_outside {
        return gpui::Corners::default();
    }
    let native = peek_native_corners(shown, gap, bar);
    gpui::Corners {
        top_left: if top_outside {
            native.top_left
        } else {
            gpui::px(0.0)
        },
        top_right: if top_outside {
            native.top_right
        } else {
            gpui::px(0.0)
        },
        bottom_right: if bottom_outside {
            native.bottom_right
        } else {
            gpui::px(0.0)
        },
        bottom_left: if bottom_outside {
            native.bottom_left
        } else {
            gpui::px(0.0)
        },
    }
}

pub fn peek_native_corners(shown: &PeekFrame, gap: f32, bar: bool) -> gpui::Corners<gpui::Pixels> {
    let scale = shown.page.s.max(1e-3);
    let filleted = shown.chrome_alpha >= LEAST_SHOWN_OPACITY;
    let inside = if filleted {
        NATIVE_CORNER_INSIDE_FILLET
    } else {
        1.0
    };
    let top_radius = shown.top_radius / scale;
    let top = if !bar && filleted && top_radius > 0.0 {
        let floor = native_corner_inside_card(gap / scale, SMALL_WINDOW_RADIUS / scale);
        (top_radius * inside).max(floor).min(top_radius)
    } else {
        top_radius * inside
    };
    let bottom_radius = shown.bottom_radius / scale;
    let bottom = if filleted && bottom_radius > 0.0 {
        let floor = native_corner_inside_card(gap / scale, SMALL_WINDOW_RADIUS / scale);
        (bottom_radius * inside).max(floor).min(bottom_radius)
    } else {
        bottom_radius * inside
    };
    gpui::Corners {
        top_left: gpui::px(top),
        top_right: gpui::px(top),
        bottom_right: gpui::px(bottom),
        bottom_left: gpui::px(bottom),
    }
}

pub fn loading_glow(c: &Chrome, tab: &Tab, page: Rect) -> AnyElement {
    let glow_w = crate::window::page_overlays::loading_glow_width(page.w);
    let glow_h = crate::window::page_overlays::LOADING_GLOW_HEIGHT.min(page.h.max(0.0));
    let page_ground = ardia_state::adaptive_dark::page_tint(c.state, tab, c.look.app_dark(c.state))
        .map(crate::primitives::theme_bridge::hsla);
    div()
        .id("peek-loading-glow")
        .a11y(
            crate::primitives::a11y::Role::ProgressIndicator,
            "Loading page",
        )
        .debug_selector(|| "peek-loading-glow".into())
        .absolute()
        .left(px((page.w - glow_w) / 2.0))
        .top_0()
        .w(px(glow_w))
        .h(px(glow_h))
        .child(crate::content::load_fill::edge_layers(
            crate::content::load_fill::LoadFrame {
                filled: crate::content::load_fill::filled_at(tab.live.progress, glow_w),
                opacity: 1.0,
                comet: 0.0,
            },
            crate::content::load_color::legible_on_known(
                crate::content::toolbar::field_load_color(c),
                page_ground,
            ),
            glow_w,
            glow_h,
            &crate::content::load_fill::centred_fade(
                crate::window::page_overlays::LOADING_GLOW_EDGE_SHARE,
            ),
        ))
        .into_any_element()
}

pub fn peek_native_hole(shown: &PeekFrame, gap: f32, bar: bool) -> gpui::Corners<gpui::Pixels> {
    let scale = shown.page.s.max(1e-3);
    let bottom = shown.bottom_radius / scale;
    let top = shown.top_radius / scale;
    let bottom_outside = shown.chrome_alpha >= LEAST_SHOWN_OPACITY
        && fillet_outline(bottom, gap / scale, SMALL_WINDOW_RADIUS / scale)
            .is_some_and(|outline| outline.is_empty());
    let top_outside = !bar
        && shown.chrome_alpha >= LEAST_SHOWN_OPACITY
        && fillet_outline(top, gap / scale, SMALL_WINDOW_RADIUS / scale)
            .is_some_and(|outline| outline.is_empty());
    if !bottom_outside && !top_outside {
        return gpui::Corners::default();
    }
    let native = peek_native_corners(shown, gap, bar);
    gpui::Corners {
        top_left: if top_outside {
            native.top_left
        } else {
            gpui::px(0.0)
        },
        top_right: if top_outside {
            native.top_right
        } else {
            gpui::px(0.0)
        },
        bottom_right: if bottom_outside {
            native.bottom_right
        } else {
            gpui::px(0.0)
        },
        bottom_left: if bottom_outside {
            native.bottom_left
        } else {
            gpui::px(0.0)
        },
    }
}

pub fn peek_native_corners(shown: &PeekFrame, gap: f32, bar: bool) -> gpui::Corners<gpui::Pixels> {
    let scale = shown.page.s.max(1e-3);
    let filleted = shown.chrome_alpha >= LEAST_SHOWN_OPACITY;
    let inside = if filleted {
        NATIVE_CORNER_INSIDE_FILLET
    } else {
        1.0
    };
    let top_radius = shown.top_radius / scale;
    let top = if !bar && filleted && top_radius > 0.0 {
        let floor = native_corner_inside_card(gap / scale, SMALL_WINDOW_RADIUS / scale);
        (top_radius * inside).max(floor).min(top_radius)
    } else {
        top_radius * inside
    };
    let bottom_radius = shown.bottom_radius / scale;
    let bottom = if filleted && bottom_radius > 0.0 {
        let floor = native_corner_inside_card(gap / scale, SMALL_WINDOW_RADIUS / scale);
        (bottom_radius * inside).max(floor).min(bottom_radius)
    } else {
        bottom_radius * inside
    };
    gpui::Corners {
        top_left: gpui::px(top),
        top_right: gpui::px(top),
        bottom_right: gpui::px(bottom),
        bottom_left: gpui::px(bottom),
    }
}
