mod layout;
mod slots;
mod suggestions;

use crate::chrome_slots;
use suggestions::suggestion_list;

use layout::{Footer, fit_toolbar, snap};
pub use layout::{field_height, list_room};
use std::time::Duration;

use crate::primitives::a11y::{Accessible, Role};
use crate::scale::px;
use ardia_state::model::EffectiveLayout;
use ardia_state::omnibox::site_search::SearchScope;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::tabs::SecurityState;
use ardia_state::windows::WindowKind;
use ardia_theme::FieldSurface;
use ardia_theme::RgbaColor;
use ardia_theme::layout::{sidebar, toolbar};
use ardia_theme::theme_look::Metric;
use gpui::{
    Animation, AnimationExt, AnyElement, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, SharedString, Styled, div, prelude::*,
};

use crate::look::Look;
use crate::msg::Msg;
use crate::omnibox::frame::{
    Frame, UrlAnchor, Variant, centred_frame, dropdown_frame, field_frame_for, floating_frame,
};
use crate::omnibox::labels::{
    destination_label, removable_url, row_hint, row_labels, suggestion_labels,
};
use crate::omnibox::pulse::{
    FILL_DARK, FILL_LIGHT, REST, RING_DARK, RING_LIGHT, RING_WIDTH, RISE_MS, SETTLE_MS, pulse_ink,
    scope_brand_color,
};
use crate::omnibox::{CommandPanel, PanelKey, PanelMsg, other_open_tabs};
use crate::popovers::context_menu::{MenuEntry, MenuItem, entries_menu, sections};
use crate::primitives::controls::{IconButton, shadow, tooltip};
use crate::primitives::favicon::{favicon_of, render_favicon};
use crate::primitives::glass::GlassState;
use crate::primitives::glass_states::{GlassBacking, GlassStates, stateful_glass_in};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::text_input::{
    AcceptCompletion, Backspace, Copy, InputStyle, NextLine, PreviousLine,
};
use crate::primitives::theme_bridge::hsla;
use crate::window::chrome::Chrome;
use crate::window::layout::{Rect, field_gap};

pub const ICON_SLOT: f32 = 18.0;
pub const LEADING_ICON: f32 = 18.0;
pub const PANEL_ROW: f32 = 55.0;
pub const HERO_ROW: f32 = 60.0;
pub const PANEL_ICON_LEFT: f32 = 21.0;
pub const HERO_ICON_LEFT: f32 = 18.0;
pub const FIELD_RIGHT: f32 = 18.0;
pub const PANEL_GAP: f32 = 6.5;
pub const FIELD_TEXT_INSET: f32 = 2.5;
pub const HERO_GAP: f32 = 8.0;
pub const DROPDOWN_ROW: f32 = 44.0;
pub const DROPDOWN_LEFT: f32 = 13.0;
pub const DROPDOWN_RIGHT: f32 = 9.0;
pub const DROPDOWN_GAP: f32 = 9.0;
pub const SITE_CONTROLS_GLYPH: f32 = 15.0;
pub const SITE_CONTROLS_BOX: f32 = 26.0;
pub const BOTTOM_LEFT: f32 = 14.0;
pub const BOTTOM_HERO_LEFT: f32 = 13.0;
pub const BOTTOM_RIGHT: f32 = 13.0;
pub const BOTTOM_HERO_RIGHT: f32 = 15.0;
pub const BOTTOM_HEIGHT: f32 = 52.0;
pub const BOTTOM_HERO_HEIGHT: f32 = 43.0;
pub const BOTTOM_HERO_BELOW: f32 = 8.0;
pub const FOOTERLESS_BELOW: f32 = 9.5;
pub const MIC_GLYPH: f32 = 14.0;
pub const MIC_BOX: f32 = 30.0;
pub const MIC_RADIUS: f32 = 7.0;
pub const CHIP_HEIGHT: f32 = 32.0;
pub const CHIP_LEFT: f32 = 9.0;
pub const CHIP_RIGHT: f32 = 12.0;
pub const CHIP_GAP: f32 = 5.0;
pub const CHIP_GLYPH: f32 = 10.0;
pub const CHIP_GLYPH_BOX: f32 = 14.0;
pub const GO_BEFORE: f32 = 8.0;
const COMPACT_PAD: f32 = 3.0;
pub const GO_MIN_WIDTH: f32 = 99.0;
pub const GO_HEIGHT: f32 = 32.0;
pub const GO_PAD_X: f32 = 16.0;
pub const GO_GAP: f32 = 6.0;
pub const GO_GLYPH: f32 = 11.0;
pub const GO_GLYPH_BOX: f32 = 14.0;
pub const GO_GLYPH_ALPHA: f32 = 0x99 as f32 / 255.0;
pub const GO_HOVER_OPACITY: f32 = 0.9;
pub const GO_PRESSED_OPACITY: f32 = 0.78;
pub const LIST_X: f32 = 8.0;
pub const DROPDOWN_LIST_X: f32 = 6.0;
pub const LIST_BELOW: f32 = 2.0;
pub const DROPDOWN_LIST_BELOW: f32 = 6.0;
pub const ROW_HEIGHT: f32 = 36.0;
pub const ROW_GAP_Y: f32 = 2.0;
#[cfg(test)]
const ROW_PITCH: f32 = ROW_HEIGHT + 2.0 * ROW_GAP_Y;
pub const ROW_RADIUS: f32 = 8.0;
pub const ROW_PAD_X: f32 = 13.0;
const SELECTION_WIDTH: f32 = 3.0;
const SELECTION_HEIGHT: f32 = 18.0;
pub const ROW_GAP: f32 = 11.0;
pub const ROW_ICON: f32 = 13.0;
pub const ROW_CALC_ICON: f32 = 14.0;
pub const ROW_ICON_BOX: f32 = 16.0;
pub const ICON_TILE: f32 = 24.0;
pub const ICON_TILE_RADIUS: f32 = 5.0;
pub const HINT_KEY_HEIGHT: f32 = 24.0;
pub const HINT_KEY_PAD_X: f32 = 6.0;
pub const HINT_KEY_RADIUS: f32 = 5.0;
pub const HINT_GAP: f32 = 8.0;
pub const REMOVE_BOX: f32 = 22.0;
pub const REMOVE_GLYPH: f32 = 10.0;
pub const REMOVE_RADIUS: f32 = 6.0;
pub const SELECTED_ALPHA_DARK: f32 = ardia_theme::tokens::COMMAND_BAR_POWER_UP_ALPHA_DARK;
pub const SELECTED_ALPHA_LIGHT: f32 = ardia_theme::tokens::COMMAND_BAR_POWER_UP_ALPHA_LIGHT;
pub const SCOPE_HEIGHT: f32 = 26.0;
pub const SCOPE_HERO_HEIGHT: f32 = 28.0;
pub const SCOPE_RADIUS: f32 = 8.0;
pub const SCOPE_LEFT: f32 = 7.0;
pub const SCOPE_RIGHT: f32 = 9.0;
pub const SCOPE_GAP: f32 = 6.0;
pub const SCOPE_FAVICON: f32 = 14.0;
pub const SCOPE_MAX_WIDTH: f32 = 220.0;
pub const HERO_RADIUS: f32 = 20.0;
pub const DROPDOWN_RADIUS: f32 = 12.0;
pub const HAIRLINE: f32 = 0.5;
pub const DIVIDER: f32 = 1.0;
pub const HERO_INSET: f32 = 0.5;
pub const DIALOG_SHADOW_Y: f32 = 10.0;
pub const DIALOG_SHADOW_BLUR: f32 = 24.0;
pub fn font_panel() -> f32 {
    crate::primitives::tokens::type_size::body()
}
pub const HERO_FIELD_LIFT: f32 = -1.0;
pub const FIELD_LIFT: f32 = -0.5;
pub fn font_title() -> f32 {
    crate::primitives::tokens::type_size::title()
}
pub fn font_hero() -> f32 {
    crate::primitives::tokens::type_size::large()
}
pub fn font_small() -> f32 {
    crate::primitives::tokens::type_size::small()
}
pub const GO_GLASS: GlassStates = GlassStates {
    rest: Some(GlassState::Lit),
    lit: GlassState::Pressed,
    pressed: Some(GlassState::Active),
};

fn native_glass(c: &Footer, group: SharedString, radius: f32, states: GlassStates) -> AnyElement {
    stateful_glass_in(group, &c.look, radius, states, GlassBacking::Native).into_any_element()
}

pub fn field_font(variant: Variant) -> f32 {
    if let Some(size) = variant.tuned(Metric::CommandBarInputText) {
        return size;
    }
    match variant {
        Variant::Hero => font_hero(),
        Variant::Floating | Variant::Dropdown => font_title(),
        Variant::Panel => font_panel(),
    }
}

pub fn field_lift(variant: Variant) -> f32 {
    if variant.hero() {
        HERO_FIELD_LIFT
    } else {
        FIELD_LIFT
    }
}

pub fn field_style(look: &Look, variant: Variant) -> InputStyle {
    let themed = InputStyle::themed(look, FieldSurface::NtpBarSolid);
    InputStyle {
        text: command_text(&look.theme.roles, variant, themed.text),
        font_size: field_font(variant),
        ..themed
    }
}

pub fn field_row_height(variant: Variant, compact: bool) -> f32 {
    if let Some(height) = variant.tuned(Metric::CommandBarInputHeight) {
        return height;
    }
    match variant {
        Variant::Hero => HERO_ROW,
        Variant::Dropdown => DROPDOWN_ROW,
        Variant::Floating => PANEL_ROW,
        Variant::Panel => PANEL_ROW - 2.0 * toolbar::compact_lift(toolbar::row(compact)),
    }
}

fn themed_overlay_role(variant: Variant, name: &str, dark: bool) -> bool {
    variant.overlay() && ardia_theme::theme_file::themed_role_for(name, dark)
}

fn command_text(roles: &ardia_theme::ColorRoles, variant: Variant, stock: Hsla) -> Hsla {
    if themed_overlay_role(variant, "commandBarText", roles.dark) {
        hsla(roles.command_bar_text)
    } else {
        stock
    }
}

fn command_secondary_text(roles: &ardia_theme::ColorRoles, variant: Variant, stock: Hsla) -> Hsla {
    if themed_overlay_role(variant, "commandBarSecondaryText", roles.dark) {
        hsla(roles.command_bar_secondary_text)
    } else {
        stock
    }
}

fn command_divider(roles: &ardia_theme::ColorRoles, variant: Variant) -> Option<Hsla> {
    (variant.overlay() && roles.command_bar_divider.a > 0.0)
        .then(|| hsla(roles.command_bar_divider))
}

fn command_selected_text(
    roles: &ardia_theme::ColorRoles,
    variant: Variant,
) -> Option<(Hsla, Hsla)> {
    let text = themed_overlay_role(variant, "commandBarSelectedText", roles.dark)
        .then(|| hsla(roles.command_bar_selected_text))?;
    let secondary = if themed_overlay_role(variant, "commandBarSelectedSecondaryText", roles.dark) {
        hsla(roles.command_bar_selected_secondary_text)
    } else {
        text
    };
    Some((text, secondary))
}

pub fn selected_alpha(roles: &ardia_theme::ColorRoles, variant: Variant) -> f32 {
    if themed_overlay_role(variant, "commandBarSelectedOpacity", roles.dark) {
        roles.command_bar_selected_opacity
    } else if roles.dark {
        SELECTED_ALPHA_DARK
    } else {
        SELECTED_ALPHA_LIGHT
    }
}

pub fn icon_tile(roles: &ardia_theme::ColorRoles, variant: Variant) -> Option<(Hsla, f32, f32)> {
    themed_overlay_role(variant, "commandBarIconTile", roles.dark).then(|| {
        (
            hsla(roles.command_bar_icon_tile),
            variant
                .tuned(Metric::CommandBarIconTile)
                .unwrap_or(ICON_TILE),
            variant
                .tuned(Metric::CommandBarIconTileRadius)
                .unwrap_or(ICON_TILE_RADIUS),
        )
    })
}

pub fn row_weight(variant: Variant) -> Option<FontWeight> {
    variant
        .tuned(Metric::CommandBarRowWeight)
        .map(|weight| FontWeight((weight / 100.0).round() * 100.0))
}

pub fn divider_inset(variant: Variant) -> f32 {
    variant.tuned(Metric::CommandBarDividerInset).unwrap_or(0.0)
}

pub fn hint_in_field(variant: Variant) -> bool {
    variant.overlay() && ardia_theme::theme_look::layout_options().command_bar_hint_in_field
}

pub fn open_tab_host(variant: Variant) -> bool {
    variant.overlay() && ardia_theme::theme_look::layout_options().open_tab_host
}

static REDUCE_TRANSPARENCY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn set_reduce_transparency(on: bool) {
    REDUCE_TRANSPARENCY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn reduce_transparency() -> bool {
    REDUCE_TRANSPARENCY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn material_tint(
    roles: &ardia_theme::ColorRoles,
    variant: Variant,
    reduced: bool,
) -> Option<Hsla> {
    (!reduced && themed_overlay_role(variant, "commandBarMaterialTint", roles.dark))
        .then(|| hsla(roles.command_bar_material_tint))
}

pub fn row_pitch(variant: Variant) -> f32 {
    row_height(variant) + 2.0 * row_gap_y(variant)
}

pub fn row_height(variant: Variant) -> f32 {
    variant
        .tuned(Metric::CommandBarRowHeight)
        .unwrap_or(ROW_HEIGHT)
}

pub fn row_gap_y(variant: Variant) -> f32 {
    variant
        .tuned(Metric::CommandBarRowGap)
        .map_or(ROW_GAP_Y, |gap| gap / 2.0)
}

pub fn row_radius(variant: Variant) -> f32 {
    variant
        .tuned(Metric::CommandBarRowRadius)
        .unwrap_or(ROW_RADIUS)
}

pub fn row_font(variant: Variant) -> f32 {
    variant
        .tuned(Metric::CommandBarRowText)
        .unwrap_or_else(font_title)
}

pub fn list_x(variant: Variant) -> f32 {
    match variant {
        Variant::Dropdown => DROPDOWN_LIST_X,
        _ => variant.tuned(Metric::CommandBarRowInset).unwrap_or(LIST_X),
    }
}

pub fn panel_radius(variant: Variant) -> f32 {
    match variant {
        Variant::Dropdown => DROPDOWN_RADIUS,
        _ => variant
            .tuned(Metric::CommandBarRadius)
            .unwrap_or(HERO_RADIUS),
    }
}

fn selected_fill(theme: &ardia_theme::Theme, variant: Variant) -> RgbaColor {
    let given = theme.roles.command_bar_selected;
    if given != ardia_theme::tokens::roles(theme.roles.dark).command_bar_selected {
        return given;
    }
    let themed_alpha = themed_overlay_role(variant, "commandBarSelectedOpacity", theme.roles.dark);
    match theme.power_up_color.filter(|_| themed_alpha) {
        Some(color) => color.with_alpha(color.a * selected_alpha(&theme.roles, variant)),
        None => theme.command_bar_selected(),
    }
}

fn incognito(c: &Chrome) -> bool {
    c.window.kind == WindowKind::Incognito
}

pub fn url_anchor(c: &Chrome) -> UrlAnchor {
    let card = c.layout.card;
    let row = toolbar::row(c.state.settings.compact_toolbar);
    let sidebar_toggle =
        c.layout.layout != EffectiveLayout::TopStrip && c.window.kind.shows_sidebar();
    let active = c.active.map(|t| &t.id);
    let feed =
        crate::content::toolbar_extensions::feed_from_host(c.host.as_ref(), &c.window.id, active);
    let casting = active.is_some_and(|tab| feed.casting.contains(tab));
    let corner_room = crate::window::caption_buttons::toolbar_corner_room(
        c.layout,
        crate::window::caption_buttons::platform(),
        card.w,
    );
    let mut plan = crate::content::toolbar::plan(
        row,
        (card.w - corner_room).max(0.0),
        c.layout.frame.radius,
        sidebar_toggle,
        casting,
        feed.actions_of(&c.window.profile_id).len(),
    );
    if chrome_slots::any() && active.is_none_or(|id| c.state.split_of(id.as_str()).is_none()) {
        plan.reserve_plugins(c, c.active.map(|tab| tab.as_ref()));
    }
    UrlAnchor {
        left: card.x + plan.field_left,
        top: card.y,
        width: plan.field_width,
    }
}

pub fn sidebar_field_anchor(c: &Chrome) -> Option<UrlAnchor> {
    if ardia_theme::theme_look::hides("addressField")
        || ardia_theme::theme_look::address_field_bottom()
    {
        return None;
    }
    let shown = c.layout.shown_sidebar()?;
    Some(UrlAnchor {
        left: shown.x + sidebar::inset(),
        top: shown.y + c.layout.first_row_top - field_gap() - sidebar::field_height(),
        width: (shown.w - 2.0 * sidebar::inset()).max(0.0),
    })
}

pub fn dropdown_anchor(c: &Chrome) -> Option<UrlAnchor> {
    if c.window.kind == WindowKind::LittleArdia {
        return Some(crate::little_ardia::field_anchor(c));
    }
    sidebar_field_anchor(c)
}

pub fn dropdown_field_row(c: &Chrome) -> f32 {
    if c.window.kind == WindowKind::LittleArdia {
        crate::little_ardia::small_chrome::SMALL_FIELD_HEIGHT
    } else {
        sidebar::field_height()
    }
}

pub fn panel_frame(c: &Chrome, variant: Variant, has_results: bool) -> Frame {
    let width = c.layout.width;
    match variant {
        Variant::Hero => {
            let bar = crate::ntp::hero_geometry(c, c.layout.page(), has_results).bar;
            Frame {
                left: bar.x,
                top: bar.y,
                width: bar.w,
            }
        }
        Variant::Floating => floating_frame(c.layout.card, width),
        Variant::Dropdown => match dropdown_anchor(c) {
            Some(anchor) => dropdown_frame(anchor, c.layout.trailing, width),
            None => centred_frame(c.layout.card, width),
        },
        Variant::Panel => {
            let insecure = c.active.is_some_and(|t| {
                matches!(
                    t.live.security,
                    SecurityState::Insecure | SecurityState::Dangerous
                )
            });
            let caption_room = crate::window::caption_buttons::toolbar_corner_room(
                c.layout,
                crate::window::caption_buttons::platform(),
                c.layout.card.w,
            );
            let reach = if caption_room > 0.0 {
                c.layout.card.right() - caption_room + crate::omnibox::frame::WINDOW_MARGIN
            } else {
                width
            };
            let frame = field_frame_for(
                url_anchor(c),
                insecure,
                crate::content::toolbar::shows_incognito_badge_for_active(c),
                reach,
            );
            fit_toolbar(c, frame, reach)
        }
    }
}

pub fn suggestion_icon(c: &Chrome, s: &Suggestion, tint: Hsla) -> AnyElement {
    let glyph = |name: Icon, size: f32| {
        div()
            .flex_none()
            .size(px(ROW_ICON_BOX))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(name, size, tint))
            .into_any_element()
    };
    match s {
        Suggestion::Page {
            url,
            title,
            favicon,
            ..
        } => {
            let shown = favicon_of(url, favicon.as_deref(), None, title);
            render_favicon(
                &c.resolve_page_favicon(shown, url, &c.window.profile_id),
                ROW_ICON_BOX,
                c.p,
            )
        }
        Suggestion::Search { .. } => glyph(Icon::Search, ROW_ICON),
        Suggestion::Calc { .. } => glyph(Icon::EqualCircle, ROW_CALC_ICON),
        Suggestion::Action { icon: name, .. } => div()
            .flex_none()
            .size(px(ROW_ICON_BOX))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::primitives::icons::symbol_icon(
                SharedString::from(
                    name.clone()
                        .unwrap_or_else(|| Icon::Command.symbol_name().to_owned()),
                ),
                Icon::Command,
                ROW_ICON,
                tint,
            ))
            .into_any_element(),
        Suggestion::Provider {
            url, icon, title, ..
        } => {
            let shown = favicon_of(url, icon.as_deref(), None, title);
            render_favicon(
                &c.resolve_page_favicon(shown, url, &c.window.profile_id),
                ROW_ICON_BOX,
                c.p,
            )
        }
        Suggestion::Extension { id, .. } => {
            let list = c.host.extensions(&c.window.id);
            match list.find(id).and_then(|x| x.icon.clone()) {
                Some(image) => gpui::img(image)
                    .flex_none()
                    .size(px(ROW_ICON_BOX))
                    .into_any_element(),
                None => glyph(Icon::PuzzleExtension, ROW_ICON),
            }
        }
    }
}

fn favicon_row(s: &Suggestion) -> bool {
    matches!(
        s,
        Suggestion::Page { .. } | Suggestion::Provider { .. } | Suggestion::Extension { .. }
    )
}

fn row_icon(c: &Chrome, s: &Suggestion, variant: Variant, selected: bool) -> AnyElement {
    let glyph = suggestion_icon(c, s, c.p.text_secondary);
    match icon_tile(&c.look.theme.roles, variant).filter(|_| selected && favicon_row(s)) {
        Some((fill, size, radius)) => {
            let out = (size - ROW_ICON_BOX) / 2.0;
            div()
                .debug_selector(|| "suggestion-icon-tile".into())
                .flex_none()
                .relative()
                .size(px(ROW_ICON_BOX))
                .child(
                    div()
                        .absolute()
                        .left(px(-out))
                        .top(px(-out))
                        .size(px(size))
                        .rounded(px(radius))
                        .bg(fill),
                )
                .child(div().relative().size(px(ROW_ICON_BOX)).child(glyph))
                .into_any_element()
        }
        None => glyph,
    }
}

pub fn leading_icon_size(variant: Variant) -> f32 {
    variant
        .tuned(Metric::CommandBarIconSize)
        .unwrap_or(LEADING_ICON)
}

pub fn field_row_insets(variant: Variant) -> (f32, f32, f32) {
    let (left, right, gap) = match variant {
        Variant::Dropdown => (DROPDOWN_LEFT, DROPDOWN_RIGHT, DROPDOWN_GAP),
        Variant::Hero => (HERO_ICON_LEFT, FIELD_RIGHT, HERO_GAP),
        _ => (PANEL_ICON_LEFT, FIELD_RIGHT, PANEL_GAP),
    };
    let left = variant.tuned(Metric::CommandBarIconLeft).unwrap_or(left);
    let gap = variant
        .tuned(Metric::CommandBarTextLeft)
        .map_or(gap, |text| {
            (text - left - ICON_SLOT - FIELD_TEXT_INSET).max(0.0)
        });
    (left, right, gap)
}

fn leading_icon(c: &Chrome, variant: Variant, panel: Option<&CommandPanel>) -> AnyElement {
    let current = panel.and_then(|p| p.chosen());
    let typed = panel.is_some_and(|p| !p.typed().is_empty() || p.scope.is_some());
    let slot = div()
        .flex_none()
        .w(px(ICON_SLOT))
        .flex()
        .items_center()
        .justify_center();
    match current {
        Some(s)
            if typed
                && !matches!(s, Suggestion::Search { .. })
                && !(matches!(s, Suggestion::Provider { .. })
                    && panel.and_then(|p| p.scope.as_ref()).is_some_and(|scope| {
                        scope.kind == ardia_state::omnibox::site_search::ScopeKind::Provider
                    })) =>
        {
            slot.child(suggestion_icon(c, s, c.p.text))
                .into_any_element()
        }
        _ => {
            let glyph = if incognito(c) {
                Icon::Incognito
            } else {
                Icon::Search
            };
            let tint = if variant.hero() {
                c.p.text_secondary
            } else {
                c.p.text
            };
            slot.h(px(ICON_SLOT))
                .child(icon(glyph, leading_icon_size(variant), tint))
                .into_any_element()
        }
    }
}

fn scope_chip(c: &Chrome, scope: &SearchScope, large: bool) -> AnyElement {
    let mark = if scope.host.is_empty() {
        icon(Icon::TextSearch, SCOPE_FAVICON, c.p.text_secondary).into_any_element()
    } else {
        let url = format!("https://{}", scope.host);
        let site_file = crate::primitives::site_icons::site_icon(&url)
            .is_none()
            .then(|| format!("{url}/favicon.ico"));
        let shown = favicon_of(&url, site_file.as_deref(), None, &scope.name);
        render_favicon(
            &c.resolve_page_favicon(shown, &url, &c.window.profile_id),
            SCOPE_FAVICON,
            c.p,
        )
    };
    div()
        .flex_none()
        .h(px(if large {
            SCOPE_HERO_HEIGHT
        } else {
            SCOPE_HEIGHT
        }))
        .rounded(px(SCOPE_RADIUS))
        .pl(px(SCOPE_LEFT))
        .pr(px(SCOPE_RIGHT))
        .gap(px(SCOPE_GAP))
        .flex()
        .items_center()
        .bg(c.p.row_selected)
        .child(mark)
        .child(
            div()
                .max_w(px(SCOPE_MAX_WIDTH))
                .truncate()
                .text_size(px(font_title()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.p.text)
                .child(SharedString::from(scope.name.clone())),
        )
        .into_any_element()
}

fn scope_pulse(c: &Chrome, scope: &SearchScope, radius: f32) -> AnyElement {
    let neutral = c.look.theme.roles.text_primary;
    let fallback = c
        .look
        .theme
        .power_up_color
        .unwrap_or(c.look.theme.roles.accent);
    let ink = hsla(pulse_ink(
        scope_brand_color(scope),
        c.look.dark,
        neutral,
        fallback,
    ));
    let (fill, ring) = if c.look.dark {
        (FILL_DARK, RING_DARK)
    } else {
        (FILL_LIGHT, RING_LIGHT)
    };
    let total = RISE_MS + SETTLE_MS;
    let rise_share = RISE_MS as f32 / total as f32;
    let plate = div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .bg(ink.alpha(fill))
        .border(px(RING_WIDTH))
        .border_color(ink.alpha(ring));
    if crate::sidebar::motion_clock::still() {
        return plate.opacity(REST).into_any_element();
    }
    plate
        .with_animation(
            SharedString::from(format!("scope-pulse:{}:{}", scope.name, scope.host)),
            Animation::new(Duration::from_millis(total)),
            move |pulse, t| {
                let glow = if t < rise_share {
                    let x = t / rise_share;
                    1.0 - (1.0 - x).powi(3)
                } else {
                    let x = (t - rise_share) / (1.0 - rise_share);
                    let eased = if x < 0.5 {
                        2.0 * x * x
                    } else {
                        1.0 - (-2.0 * x + 2.0).powi(2) / 2.0
                    };
                    1.0 + (REST - 1.0) * eased
                };
                pulse.opacity(glow)
            },
        )
        .into_any_element()
}

fn static_field(c: &Chrome, variant: Variant) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .mt(px(field_lift(variant)))
        .h(px((field_font(variant) * 1.3).round()))
        .line_height(px((field_font(variant) * 1.3).round()))
        .text_size(px(field_font(variant)))
        .text_color(c.p.placeholder)
        .child(SharedString::from(crate::omnibox::placeholder(
            None,
            incognito(c),
        )))
        .into_any_element()
}

fn row_title(c: &Chrome, s: &Suggestion, variant: Variant, selected: bool) -> AnyElement {
    let (title, accessory) = row_labels(s, open_tab_host(variant));
    let roles = &c.look.theme.roles;
    let (text, secondary) = selected
        .then(|| command_selected_text(roles, variant))
        .flatten()
        .unwrap_or_else(|| {
            (
                command_text(roles, variant, c.p.text),
                command_secondary_text(roles, variant, c.p.text_secondary),
            )
        });
    div()
        .when_some(row_weight(variant), |this, weight| this.font_weight(weight))
        .flex_shrink(1.)
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_size(px(row_font(variant)))
        .child(
            div()
                .flex_shrink(0.)
                .max_w_full()
                .truncate()
                .text_color(text)
                .child(SharedString::from(title)),
        )
        .when_some(accessory, |this, accessory| {
            this.child(
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .truncate()
                    .text_color(secondary)
                    .child(SharedString::from(format!(" — {accessory}"))),
            )
        })
        .into_any_element()
}

pub fn split_tab_hint(hint: String) -> (String, bool) {
    match hint
        .strip_suffix("  \u{21e5}")
        .or_else(|| hint.strip_suffix('\u{21e5}'))
    {
        Some(prefix) => (prefix.trim_end().to_owned(), true),
        None => (hint, false),
    }
}

fn field_hint(c: &Chrome, variant: Variant, hint: String) -> AnyElement {
    let (label, tab) = split_tab_hint(hint);
    let roles = &c.look.theme.roles;
    let key_fill = if themed_overlay_role(variant, "commandBarHintKey", roles.dark) {
        hsla(roles.command_bar_hint_key)
    } else {
        c.p.command_hover
    };
    div()
        .debug_selector(|| "command-field-hint".into())
        .flex_none()
        .flex()
        .items_center()
        .gap(px(HINT_GAP))
        .whitespace_nowrap()
        .text_size(px(row_font(variant)))
        .child(
            div()
                .text_color(command_secondary_text(roles, variant, c.p.text_tertiary))
                .child(SharedString::from(label)),
        )
        .when(tab, |this| {
            this.child(
                div()
                    .debug_selector(|| "command-field-hint-key".into())
                    .flex_none()
                    .h(px(HINT_KEY_HEIGHT))
                    .px(px(HINT_KEY_PAD_X))
                    .rounded(px(HINT_KEY_RADIUS))
                    .bg(key_fill)
                    .flex()
                    .items_center()
                    .text_color(command_text(roles, variant, c.p.text_secondary))
                    .child(SharedString::new_static("Tab")),
            )
        })
        .into_any_element()
}

fn suggestion_row(
    c: &Chrome,
    variant: Variant,
    index: usize,
    s: &Suggestion,
    selected: bool,
    trailing: Option<String>,
    live: bool,
) -> AnyElement {
    let moved = trailing.is_some() && hint_in_field(variant);
    let hint = trailing.or_else(|| row_hint(s));
    let removable = live && removable_url(Some(s)).is_some();
    let group = SharedString::from(format!("suggestion-row-{index}"));
    let hover_fill = c.p.command_hover;
    let pick = c.emit.clone();
    let remove = c.emit.clone();
    let remove_shown = removable;
    let spoken = match suggestion_labels(s) {
        (title, Some(accessory)) => format!("{title} \u{2014} {accessory}"),
        (title, None) => title,
    };
    let parsed_hint = hint.map(split_tab_hint);
    let spoken = match &parsed_hint {
        Some((label, true)) => format!("{spoken} \u{2014} {label}, Press Tab"),
        Some((label, false)) => format!("{spoken} \u{2014} {label}"),
        None => spoken,
    };
    let parsed_hint = parsed_hint.filter(|_| !moved);
    div()
        .id(("suggestion", index))
        .a11y(Role::ListBoxOption, spoken)
        .aria_selected(selected)
        .debug_selector(move || format!("suggestion-{index}"))
        .group(group.clone())
        .h(px(row_height(variant)))
        .my(px(row_gap_y(variant)))
        .rounded(px(row_radius(variant)))
        .px(px(ROW_PAD_X))
        .gap(px(ROW_GAP))
        .flex()
        .items_center()
        .when(selected, |this| {
            let theme = &c.look.theme;
            let fill = selected_fill(theme, variant);
            let row = fill.over(theme.roles.ntp_bar_solid);
            let ink = ardia_theme::ink_on(&[row], theme.dark());
            this.bg(hsla(fill)).child(
                div()
                    .debug_selector(|| "suggestion-selection".into())
                    .absolute()
                    .left(px((ROW_PAD_X - SELECTION_WIDTH) / 2.))
                    .top(px((row_height(variant) - SELECTION_HEIGHT) / 2.))
                    .w(px(SELECTION_WIDTH))
                    .h(px(SELECTION_HEIGHT))
                    .rounded_full()
                    .bg(hsla(ink)),
            )
        })
        .when(!selected, |this| {
            this.hover(move |style| style.bg(hover_fill))
        })
        .when(live, |this| {
            this.on_click(move |_, window, cx| {
                pick.send(Msg::Panel(PanelMsg::Pick(index)), window, cx)
            })
        })
        .child(row_icon(c, s, variant, selected))
        .child(row_title(c, s, variant, selected))
        .child(div().flex_1())
        .when_some(parsed_hint, |this, (label, has_tab)| {
            this.child(
                div()
                    .debug_selector(move || format!("suggestion-hint-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .flex_shrink(1.0)
                    .min_w_0()
                    .max_w(px(180.))
                    .text_size(px(font_small()))
                    .text_color(c.p.text_tertiary)
                    .child(
                        crate::primitives::fade_label::fade_label(
                            label,
                            c.p.text_tertiary,
                            font_small(),
                        )
                        .hug(),
                    )
                    .when(has_tab, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .child(SharedString::new_static("\u{21e5}")),
                        )
                    }),
            )
        })
        .when(remove_shown, |this| {
            let hover = c.p.toolbar_hover;
            let pressed = c.p.toolbar_pressed;
            this.child(
                div()
                    .id(("suggestion-remove", index))
                    .a11y_button("Remove from History")
                    .debug_selector(move || format!("suggestion-remove-{index}"))
                    .flex_none()
                    .size(px(REMOVE_BOX))
                    .rounded(px(REMOVE_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!selected, |this| {
                        this.opacity(0.)
                            .group_hover(group.clone(), |style| style.opacity(1.))
                    })
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .tooltip(tooltip("Remove from History".into(), c.p))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        remove.send(Msg::Panel(PanelMsg::Remove(index)), window, cx);
                    })
                    .child(icon(Icon::XMark, REMOVE_GLYPH, c.p.text_secondary)),
            )
        })
        .into_any_element()
}

pub fn list_below(variant: Variant) -> f32 {
    if variant == Variant::Dropdown {
        DROPDOWN_LIST_BELOW
    } else {
        LIST_BELOW
    }
}

pub fn list_height(c: &Chrome, variant: Variant, rows: usize) -> f32 {
    if rows == 0 {
        0.0
    } else {
        rows as f32 * snap(c, row_pitch(variant)) + snap(c, list_below(variant))
    }
}

pub fn footer_shown(variant: Variant) -> bool {
    match variant {
        Variant::Dropdown => false,
        Variant::Hero => true,
        Variant::Panel | Variant::Floating => !ardia_theme::theme_look::hides("commandBarFooter"),
    }
}

pub fn bottom_height(variant: Variant, list: f32) -> f32 {
    match variant {
        Variant::Dropdown => 0.0,
        Variant::Hero => BOTTOM_HERO_HEIGHT + BOTTOM_HERO_BELOW,
        _ if footer_shown(variant) => BOTTOM_HEIGHT,
        _ if list > 0.0 => FOOTERLESS_BELOW,
        _ => 0.0,
    }
}

pub fn panel_height(c: &Chrome, variant: Variant, list: f32) -> f32 {
    let bottom = match variant {
        Variant::Dropdown => 0.0,
        Variant::Hero => {
            snap(c, BOTTOM_HERO_HEIGHT) + snap(c, BOTTOM_HERO_BELOW) + 2.0 * snap(c, HERO_INSET)
        }
        _ => snap(c, bottom_height(variant, list)),
    };
    field_height(c, variant) + list + bottom
}

fn add_chip(c: &Footer, compact: bool) -> AnyElement {
    let p = c.look.p;
    let glass = c.look.glass;
    let emit = c.emit.clone();
    let group = SharedString::new_static("command-add-chip");
    div()
        .id("command-add")
        .a11y_button("Open a tab or file")
        .debug_selector(|| "command-add".into())
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(CHIP_HEIGHT))
        .rounded(px(CHIP_HEIGHT / 2.0))
        .when(!compact, |this| {
            this.pl(px(CHIP_LEFT)).pr(px(CHIP_RIGHT)).gap(px(CHIP_GAP))
        })
        .when(compact, |this| {
            this.w(px(CHIP_HEIGHT))
                .justify_center()
                .tooltip(tooltip(crate::i18n::t("Open a tab or file").into(), &p))
        })
        .flex()
        .items_center()
        .cursor_pointer()
        .when(glass, |this| {
            this.child(native_glass(
                c,
                group.clone(),
                CHIP_HEIGHT / 2.0,
                GlassStates::TILE,
            ))
            .active(move |style| style.bg(p.toolbar_pressed))
        })
        .when(!glass, |this| {
            this.border(px(1.))
                .border_color(p.chip_border)
                .hover(move |style| style.bg(p.row_hover))
                .active(move |style| style.bg(p.toolbar_pressed))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            emit.send(
                Msg::Panel(PanelMsg::AddMenu(Some(event.position()))),
                window,
                cx,
            )
        })
        .child(
            div()
                .relative()
                .flex_none()
                .size(px(CHIP_GLYPH_BOX))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(Icon::ArrowUpRight, CHIP_GLYPH, p.chip_text)
                        .weight(crate::icon_picker::symbols::SymbolWeight::Medium),
                ),
        )
        .children((!compact).then(|| {
            div()
                .debug_selector(|| "command-add-label".into())
                .relative()
                .whitespace_nowrap()
                .text_size(px(font_panel()))
                .text_color(p.chip_text)
                .child(crate::i18n::t("Open a tab or file"))
        }))
        .into_any_element()
}

fn dictate_button(c: &Footer, id: &'static str) -> AnyElement {
    let glyph = hsla(c.look.theme.quiet_bar_glyph());
    let emit = c.emit.clone();
    if !c.look.glass {
        return IconButton::new(id, Icon::Mic, &c.look.p)
            .selector(id)
            .square(MIC_BOX, MIC_RADIUS)
            .glyph(MIC_GLYPH)
            .color(glyph)
            .tooltip("Dictate", &c.look.p)
            .on_click(move |_, window, cx| emit.send(Msg::Panel(PanelMsg::Dictate), window, cx))
            .into_any_element();
    }
    let pressed = c.look.p.toolbar_pressed;
    let group = SharedString::new_static(id);
    div()
        .id(id)
        .debug_selector(move || id.into())
        .a11y_button("Dictate")
        .group(group.clone())
        .relative()
        .flex_none()
        .size(px(GO_HEIGHT))
        .rounded(px(GO_HEIGHT / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .child(native_glass(
            c,
            group,
            GO_HEIGHT / 2.0,
            GlassStates::HOVER_ONLY,
        ))
        .active(move |style| style.bg(pressed))
        .tooltip(tooltip("Dictate".into(), &c.look.p))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| emit.send(Msg::Panel(PanelMsg::Dictate), window, cx))
        .child(div().relative().child(icon(Icon::Mic, MIC_GLYPH, glyph)))
        .into_any_element()
}

fn go_button(c: &Footer, compact: bool, icon_only: bool) -> AnyElement {
    let enabled = c.enabled;
    let glass = c.look.glass;
    let quiet = hsla(c.look.theme.quiet_go_label());
    let text = match (enabled, glass) {
        (false, _) => quiet,
        (true, true) => c.look.p.text,
        (true, false) => c.look.p.on_go,
    };
    let glyph = if enabled {
        text.opacity(GO_GLYPH_ALPHA)
    } else {
        text
    };
    let emit = c.emit.clone();
    let pressed = c.look.p.toolbar_pressed;
    let group = SharedString::new_static("command-go");
    div()
        .id("command-go")
        .a11y_button(c.label.clone())
        .aria_disabled(!enabled)
        .debug_selector(|| "command-go".into())
        .group(group.clone())
        .relative()
        .flex_none()
        .ml(px(if compact { COMPACT_PAD } else { GO_BEFORE }))
        .min_w(px(if compact { GO_HEIGHT } else { GO_MIN_WIDTH }))
        .px(px(if compact { COMPACT_PAD } else { GO_PAD_X }))
        .when(icon_only, |this| {
            this.tooltip(tooltip(c.label.clone(), &c.look.p))
        })
        .h(px(GO_HEIGHT))
        .rounded(px(GO_HEIGHT / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(GO_GAP))
        .when(!glass, |this| {
            this.bg(if enabled {
                c.look.p.go
            } else {
                hsla(c.look.theme.idle_go_fill())
            })
            .when(enabled, |this| {
                this.hover(|style| style.opacity(GO_HOVER_OPACITY))
                    .active(|style| style.opacity(GO_PRESSED_OPACITY))
            })
        })
        .when(glass, |this| {
            let states = if enabled {
                GO_GLASS
            } else {
                GlassStates::held(GlassState::Rest)
            };
            this.child(native_glass(c, group.clone(), GO_HEIGHT / 2.0, states))
                .when(enabled, |this| this.active(move |style| style.bg(pressed)))
        })
        .when(enabled, |this| {
            this.cursor_pointer()
                .on_click(move |_, window, cx| emit.send(Msg::Panel(PanelMsg::Go), window, cx))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children((!icon_only).then(|| {
            div()
                .debug_selector(|| "command-go-label".into())
                .relative()
                .whitespace_nowrap()
                .text_size(px(font_title()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text)
                .child(c.label.clone())
        }))
        .children((!compact || icon_only).then(|| {
            div()
                .debug_selector(|| "command-go-return".into())
                .relative()
                .flex_none()
                .size(px(GO_GLYPH_BOX))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon(Icon::Return, GO_GLYPH, glyph)
                        .weight(crate::icon_picker::symbols::SymbolWeight::Medium),
                )
        }))
        .into_any_element()
}

fn bottom_row(c: &Footer, [left, right]: [f32; 2], add: AnyElement, go: AnyElement) -> AnyElement {
    let hero = c.hero;
    let live = c.live;
    div()
        .flex_none()
        .flex()
        .items_center()
        .pl(px(left))
        .pr(px(right))
        .h(px(if hero {
            BOTTOM_HERO_HEIGHT
        } else {
            BOTTOM_HEIGHT
        }))
        .when(hero, |this| this.mb(px(BOTTOM_HERO_BELOW)))
        .child(add)
        .child(div().flex_1().min_w(px(COMPACT_PAD)))
        .child(dictate_button(
            c,
            if live { "command-mic" } else { "ntp-mic" },
        ))
        .child(go)
        .into_any_element()
}

fn site_controls_button(c: &Chrome) -> AnyElement {
    let emit = c.emit.clone();
    IconButton::new("command-site-controls", Icon::Info, c.p)
        .square(SITE_CONTROLS_BOX, SITE_CONTROLS_BOX / 2.0)
        .glyph(SITE_CONTROLS_GLYPH)
        .color(c.p.text_secondary)
        .tooltip("Site Controls", c.p)
        .on_click(move |_, window, cx| emit.send(Msg::Panel(PanelMsg::SiteControls), window, cx))
        .into_any_element()
}

fn body(
    c: &Chrome,
    variant: Variant,
    command: Option<(&CommandPanel, AnyElement)>,
    width: f32,
) -> gpui::Div {
    let panel = command.as_ref().map(|(panel, _)| *panel);
    let compact = c.state.settings.compact_toolbar;
    let hero = variant.hero();
    let dropdown = variant == Variant::Dropdown;
    let field = match command {
        Some((_, input)) => div()
            .debug_selector(|| "command-field".into())
            .flex_1()
            .min_w_0()
            .mt(px(field_lift(variant)))
            .child(input)
            .into_any_element(),
        None => static_field(c, variant),
    };
    let scope = panel.and_then(|p| p.scope.as_ref());
    let (left, right, gap) = field_row_insets(variant);
    let field_row = div()
        .flex_none()
        .flex()
        .items_center()
        .h(px(field_row_height(variant, compact)))
        .pl(px(left))
        .pr(px(right))
        .gap(px(gap))
        .child(leading_icon(c, variant, panel))
        .when_some(scope, |this, scope| this.child(scope_chip(c, scope, hero)))
        .child(field)
        .when_some(
            panel
                .filter(|_| hint_in_field(variant))
                .and_then(|p| p.tab_scope_hint()),
            |this, hint| this.child(field_hint(c, variant, hint)),
        )
        .when(
            dropdown
                && c.window.kind != WindowKind::LittleArdia
                && c.active.is_some_and(|t| !t.url.is_empty()),
            |this| this.child(site_controls_button(c)),
        );
    let hovered = c.emit.clone();
    let rows = div()
        .id("command-rows")
        .flex()
        .flex_col()
        .when(super::motion::live(), |this| {
            this.on_hover(move |over, window, cx| {
                hovered.send(Msg::Panel(PanelMsg::RowsHovered(*over)), window, cx)
            })
        })
        .when_some(
            panel.and_then(|p| suggestion_list(c, p, variant)),
            |this, list| this.child(list),
        )
        .when(footer_shown(variant), |this| {
            this.child(layout::footer(c, hero, width, panel))
        })
        .when(!dropdown && !footer_shown(variant), |this| {
            this.pb(px(FOOTERLESS_BELOW))
        });
    let divider = command_divider(&c.look.theme.roles, variant)
        .filter(|_| panel.is_some_and(|p| p.list_shown() && !p.result.items.is_empty()));
    let field_row = field_row.when_some(divider, |this, line| {
        this.relative().child(
            div()
                .debug_selector(|| "command-divider".into())
                .absolute()
                .left(px(divider_inset(variant)))
                .right(px(divider_inset(variant)))
                .bottom_0()
                .h(px(DIVIDER))
                .bg(line),
        )
    });
    div().flex().flex_col().child(field_row).child(rows)
}

fn surface_colors(p: &crate::look::Palette, variant: Variant) -> (gpui::Hsla, gpui::Hsla) {
    let themed = |name| !variant.hero() && ardia_theme::theme_file::themed_role_for(name, p.dark);
    (
        if themed("commandBarPanel") {
            p.command_panel
        } else {
            p.ntp_bar
        },
        if themed("commandBarBorder") {
            p.command_border
        } else {
            p.ntp_bar_border
        },
    )
}

fn dialog_shadow(roles: &ardia_theme::ColorRoles, variant: Variant) -> (f32, f32) {
    if variant.overlay() {
        (roles.command_bar_shadow_y, roles.command_bar_shadow_blur)
    } else {
        (DIALOG_SHADOW_Y, DIALOG_SHADOW_BLUR)
    }
}

fn surface(c: &Chrome, variant: Variant) -> gpui::Div {
    let p = c.p;
    let black = gpui::black();
    let radius = panel_radius(variant);
    let (fill, edge) = surface_colors(p, variant);
    let material = material_tint(&c.look.theme.roles, variant, reduce_transparency()).is_some();
    let base = div()
        .rounded(px(radius))
        .when(!material, |this| this.bg(fill))
        .border(px(HAIRLINE))
        .border_color(edge);
    if variant.hero() {
        base.p(px(HERO_INSET)).shadow(vec![
            shadow(black.opacity(0.08), 0.5, 2.),
            shadow(black.opacity(0.04), 2., 1.),
        ])
    } else {
        let (y, blur) = dialog_shadow(&c.look.theme.roles, variant);
        base.shadow(vec![shadow(
            black.opacity(c.look.theme.roles.panel_shadow_opacity),
            y,
            blur,
        )])
    }
}

pub fn hero_bar(c: &Chrome, bar: Rect, covered: bool) -> AnyElement {
    let shell = if covered {
        div().h(px(bar.h))
    } else {
        surface(c, Variant::Hero)
    };
    shell
        .id("ntp-bar")
        .debug_selector(|| "ntp-bar".into())
        .absolute()
        .left(px(bar.x))
        .top(px(bar.y))
        .w(px(bar.w))
        .cursor_text()
        .on_click(c.emit.click(Msg::OpenCommandPanel {
            new_tab: false,
            text: None,
        }))
        .child(crate::onboarding::tour::probe(
            c.window.id.clone(),
            crate::onboarding::tour::Anchor::CommandBar,
        ))
        .when(!covered, |this| {
            this.child(body(c, Variant::Hero, None, bar.w))
        })
        .into_any_element()
}

pub fn command_panel(c: &Chrome, panel: &CommandPanel) -> AnyElement {
    let variant = panel.variant;
    let frame = panel_frame(c, variant, panel.list_shown());
    let radius = panel_radius(variant);
    let keys = c.emit.clone();
    let tab_emit = c.emit.clone();
    let leave_emit = c.emit.clone();
    let next_emit = c.emit.clone();
    let previous_emit = c.emit.clone();
    let copy_emit = c.emit.clone();
    let leaves_scope = panel.scope.is_some() && panel.typed().is_empty();
    let look = super::motion::look();
    let live = look.as_ref().is_none_or(|look| look.live);
    let menu = panel.add_menu.filter(|_| live).map(|at| add_menu(c, at));
    let pose = look.map(|look| look.pose);
    let (left, top, width) = match &pose {
        Some(pose) => match pose.clip {
            Some(clip) => (clip.x, clip.y, clip.w),
            None => (frame.left + pose.dx, frame.top + pose.dy, frame.width),
        },
        None => (frame.left, frame.top, frame.width),
    };
    let clip = pose.as_ref().and_then(|pose| pose.clip);
    let material = material_tint(&c.look.theme.roles, variant, reduce_transparency());
    crate::content::web_slot::page_hole_shell(surface(c, variant).id("command-panel"), radius)
        .debug_selector(|| "command-panel".into())
        .opacity_group()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .when_some(pose.as_ref(), |this, pose| {
            this.opacity(pose.opacity)
                .when(pose.scale < 1.0, |this| this.scale(pose.scale))
        })
        .when_some(clip, |this, clip| this.h(px(clip.h)).overflow_hidden())
        .when(live, |this| {
            this.occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .capture_action(move |_: &AcceptCompletion, window, cx| {
                    cx.stop_propagation();
                    tab_emit.send(Msg::Panel(PanelMsg::Key(PanelKey::Tab)), window, cx);
                })
                .capture_action(move |_: &NextLine, window, cx| {
                    cx.stop_propagation();
                    next_emit.send(Msg::Panel(PanelMsg::Key(PanelKey::Next)), window, cx);
                })
                .capture_action(move |_: &PreviousLine, window, cx| {
                    cx.stop_propagation();
                    previous_emit.send(Msg::Panel(PanelMsg::Key(PanelKey::Previous)), window, cx);
                })
                .capture_action(move |_: &Copy, window, cx| {
                    copy_emit.send(Msg::Panel(PanelMsg::Copying), window, cx);
                })
                .capture_action(move |_: &Backspace, window, cx| {
                    if leaves_scope {
                        cx.stop_propagation();
                        leave_emit.send(
                            Msg::Panel(PanelMsg::Key(PanelKey::LeaveScope)),
                            window,
                            cx,
                        );
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if let Some(key) = panel_key(event) {
                        cx.stop_propagation();
                        keys.send(Msg::Panel(PanelMsg::Key(key)), window, cx);
                    }
                })
        })
        .when_some(material, |this, tint| {
            this.child(crate::primitives::controls::material_layer(
                crate::primitives::controls::POPOVER_MATERIAL,
                radius,
                HAIRLINE,
                c.p.surface_dark,
            ))
            .child(
                div()
                    .debug_selector(|| "command-panel-material".into())
                    .absolute()
                    .inset_0()
                    .rounded(px(ardia_theme::tokens::concentric(radius, HAIRLINE)))
                    .bg(tint),
            )
        })
        .child(
            div()
                .debug_selector(|| "command-body".into())
                .relative()
                .rounded(px(radius))
                .overflow_hidden()
                .when_some(clip, |this, clip| {
                    this.flex_none()
                        .w(px(frame.width - 2.0 * HAIRLINE))
                        .ml(px(frame.left - clip.x))
                        .mt(px(frame.top - clip.y))
                })
                .when_some(panel.scope.as_ref(), |this, scope| {
                    this.child(scope_pulse(c, scope, radius))
                })
                .child(slots::popup(c, variant, panel, frame.width, live)),
        )
        .children(menu)
        .into_any_element()
}

pub fn panel_key(event: &KeyDownEvent) -> Option<PanelKey> {
    let stroke = &event.keystroke;
    let m = stroke.modifiers;
    match stroke.key.as_str() {
        "pageup" if !m.modified() => Some(PanelKey::PageUp),
        "pagedown" if !m.modified() => Some(PanelKey::PageDown),
        "tab" if m.shift && !m.control && !m.platform && !m.alt => Some(PanelKey::Previous),
        "n" if m.control && !m.platform && !m.alt && !m.shift => Some(PanelKey::Next),
        "p" if m.control && !m.platform && !m.alt && !m.shift => Some(PanelKey::Previous),
        "delete" if m.shift && !m.platform && !m.control && !m.alt => {
            Some(PanelKey::RemoveSelected)
        }
        "enter" if m.alt || m.control || (m.platform && m.shift) => Some(PanelKey::Enter {
            meta: m.platform,
            alt: m.alt,
            shift: m.shift,
            ctrl: m.control,
        }),
        _ => None,
    }
}

pub fn add_menu_entries(
    state: &ardia_state::BrowserState,
    window: &ardia_state::WindowId,
) -> Vec<MenuEntry> {
    let tabs: Vec<MenuEntry> = other_open_tabs(state, window)
        .into_iter()
        .map(|(tab, title)| {
            MenuItem::new(format!("tab:{}", tab.as_str()), title)
                .msg(Msg::Panel(PanelMsg::SwitchTo(tab)))
                .entry()
        })
        .collect();
    let files = vec![
        MenuItem::new("files", "Open File…")
            .symbol("doc")
            .msg(Msg::Panel(PanelMsg::OpenFile))
            .entry(),
    ];
    sections(vec![tabs, files])
}

fn add_menu(c: &Chrome, at: gpui::Point<gpui::Pixels>) -> AnyElement {
    let emit = c.emit.clone();
    div()
        .child(
            gpui::deferred(
                div()
                    .id("command-add-menu-catcher")
                    .absolute()
                    .size(px(100_000.))
                    .left(px(-50_000.))
                    .top(px(-50_000.))
                    .occlude()
                    .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        emit.send(Msg::Panel(PanelMsg::AddMenu(None)), window, cx);
                    }),
            )
            .with_priority(2),
        )
        .child(entries_menu(
            c,
            "command-add-menu",
            add_menu_entries(c.state, &c.window.id),
            at,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_rows_and_fonts_follow_the_old_tokens() {
        assert_eq!(field_row_height(Variant::Panel, false), 55.0);
        assert_eq!(field_row_height(Variant::Panel, true), 55.0 - 2.0 * 7.0);
        assert_eq!(field_row_height(Variant::Hero, false), 60.0);
        assert_eq!(field_row_height(Variant::Dropdown, false), 44.0);
        assert_eq!(field_font(Variant::Panel), 13.0);
        assert_eq!(field_font(Variant::Floating), 15.0);
        assert_eq!(field_font(Variant::Hero), 17.0);
        assert!((PANEL_ICON_LEFT + ICON_SLOT + PANEL_GAP + 2.5 - 48.0).abs() < 1e-4);
        assert!(
            (HERO_INSET * 2.0 + HERO_ROW + BOTTOM_HERO_HEIGHT + BOTTOM_HERO_BELOW + 0.0 - 112.0)
                .abs()
                < 1e-4
        );
    }

    fn palettes() -> Vec<crate::look::Palette> {
        [false, true]
            .into_iter()
            .map(|dark| {
                let theme = ardia_theme::Theme::preset(
                    ardia_theme::ThemeFamily::Preset(ardia_theme::ProfileColor::Plum),
                    dark,
                );
                crate::look::Palette::new(&theme, &theme.treatment(), ardia_theme::RgbaColor::WHITE)
            })
            .collect()
    }

    const EVERY_VARIANT: [Variant; 4] = [
        Variant::Panel,
        Variant::Floating,
        Variant::Hero,
        Variant::Dropdown,
    ];

    const OVERLAY_VARIANTS: [Variant; 3] = [Variant::Panel, Variant::Floating, Variant::Dropdown];

    fn command_bar_theme() -> ardia_theme::theme_file::ParsedTheme {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"commandBarPanel":"#F9F9F9","commandBarBorder":"#00000026"},
                "dark":{"commandBarPanel":"#161616","commandBarBorder":"#FFFFFF1A"}}"##,
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        file
    }

    #[test]
    fn with_no_theme_every_surface_keeps_the_bar_colours() {
        let _here = ardia_theme::theme_file::base_theme_here(None);
        for p in palettes() {
            for variant in EVERY_VARIANT {
                assert_eq!(surface_colors(&p, variant), (p.ntp_bar, p.ntp_bar_border));
            }
        }
    }

    #[test]
    fn a_theme_that_sets_other_roles_keeps_the_bar_colours() {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"tabHover":"#0E0F101A"},"dark":{"tabHover":"#FAFBFF26"}}"##,
        );
        let _here = ardia_theme::theme_file::base_theme_here(file.roles);
        for p in palettes() {
            for variant in EVERY_VARIANT {
                assert_eq!(surface_colors(&p, variant), (p.ntp_bar, p.ntp_bar_border));
            }
        }
    }

    #[test]
    fn themed_command_bar_colours_reach_the_command_bar_overlay() {
        let _here = ardia_theme::theme_file::base_theme_here(command_bar_theme().roles);
        for (p, dark) in palettes().into_iter().zip([false, true]) {
            let roles = ardia_theme::theme_file::base_roles(dark);
            for variant in OVERLAY_VARIANTS {
                assert_eq!(
                    surface_colors(&p, variant),
                    (
                        crate::primitives::theme_bridge::hsla(roles.command_bar_panel),
                        crate::primitives::theme_bridge::hsla(roles.command_bar_border)
                    )
                );
                assert_ne!(surface_colors(&p, variant).0, p.ntp_bar);
            }
        }
    }

    #[test]
    fn themed_command_bar_colours_leave_the_new_tab_search_bar_alone() {
        let _here = ardia_theme::theme_file::base_theme_here(command_bar_theme().roles);
        for p in palettes() {
            assert_eq!(
                surface_colors(&p, Variant::Hero),
                (p.ntp_bar, p.ntp_bar_border)
            );
        }
    }

    #[test]
    fn a_command_bar_colour_themed_in_one_appearance_leaves_the_other_stock() {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"dark":{"commandBarPanel":"#161616","commandBarBorder":"#FFFFFF1A"}}"##,
        );
        let _here = ardia_theme::theme_file::base_theme_here(file.roles);
        let palettes = palettes();
        let (light, dark) = (&palettes[0], &palettes[1]);
        assert_eq!(
            surface_colors(light, Variant::Panel),
            (light.ntp_bar, light.ntp_bar_border)
        );
        assert_eq!(
            surface_colors(dark, Variant::Panel),
            (dark.command_panel, dark.command_border)
        );
    }

    #[test]
    fn a_theme_may_set_only_the_command_bar_border() {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"commandBarBorder":"#00000026"},"dark":{"commandBarBorder":"#FFFFFF1A"}}"##,
        );
        let _here = ardia_theme::theme_file::base_theme_here(file.roles);
        for p in palettes() {
            let (fill, edge) = surface_colors(&p, Variant::Panel);
            assert_eq!(fill, p.ntp_bar);
            assert_eq!(edge, p.command_border);
        }
    }

    struct TunedLook;

    impl Drop for TunedLook {
        fn drop(&mut self) {
            ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        }
    }

    fn tuned(metrics: &[(Metric, f32)]) -> TunedLook {
        let mut look = ardia_theme::theme_look::ThemeLook::default();
        for (metric, value) in metrics {
            look.tuned[*metric as usize] = Some(*value);
        }
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Override(
            Box::new(look),
        ));
        TunedLook
    }

    fn untuned() -> TunedLook {
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        TunedLook
    }

    const COMMAND_BAR_LOOK: [(Metric, f32); 8] = [
        (Metric::CommandBarInputHeight, 64.0),
        (Metric::CommandBarRowHeight, 46.0),
        (Metric::CommandBarRowGap, 4.0),
        (Metric::CommandBarRowRadius, 7.0),
        (Metric::CommandBarRadius, 14.0),
        (Metric::CommandBarRowInset, 9.5),
        (Metric::CommandBarInputText, 20.0),
        (Metric::CommandBarRowText, 14.0),
    ];

    #[test]
    fn an_untuned_command_bar_keeps_every_measure() {
        let _look = untuned();
        for variant in EVERY_VARIANT {
            assert_eq!(row_height(variant), ROW_HEIGHT);
            assert_eq!(row_gap_y(variant), ROW_GAP_Y);
            assert_eq!(row_radius(variant), ROW_RADIUS);
            assert_eq!(row_font(variant), font_title());
            assert_eq!(row_pitch(variant), ROW_PITCH);
        }
        assert_eq!(panel_radius(Variant::Dropdown), DROPDOWN_RADIUS);
        assert_eq!(list_x(Variant::Dropdown), DROPDOWN_LIST_X);
        for variant in [Variant::Panel, Variant::Floating, Variant::Hero] {
            assert_eq!(panel_radius(variant), HERO_RADIUS);
            assert_eq!(list_x(variant), LIST_X);
        }
        assert_eq!(field_row_height(Variant::Floating, false), PANEL_ROW);
        assert_eq!(field_font(Variant::Floating), 15.0);
    }

    #[test]
    fn a_tuned_command_bar_reshapes_the_overlay() {
        let _look = tuned(&COMMAND_BAR_LOOK);
        for variant in OVERLAY_VARIANTS.into_iter().filter(|v| v.overlay()) {
            assert_eq!(field_row_height(variant, false), 64.0);
            assert_eq!(field_row_height(variant, true), 64.0);
            assert_eq!(row_height(variant), 46.0);
            assert_eq!(row_gap_y(variant), 2.0);
            assert_eq!(row_radius(variant), 7.0);
            assert_eq!(panel_radius(variant), 14.0);
            assert_eq!(list_x(variant), 9.5);
            assert_eq!(field_font(variant), 20.0);
            assert_eq!(row_font(variant), 14.0);
            assert_eq!(row_pitch(variant), 50.0);
        }
    }

    #[test]
    fn an_untuned_field_row_keeps_its_icon_and_text_where_they_were() {
        let _look = untuned();
        assert_eq!(
            field_row_insets(Variant::Panel),
            (PANEL_ICON_LEFT, FIELD_RIGHT, PANEL_GAP)
        );
        assert_eq!(
            field_row_insets(Variant::Floating),
            (PANEL_ICON_LEFT, FIELD_RIGHT, PANEL_GAP)
        );
        assert_eq!(
            field_row_insets(Variant::Hero),
            (HERO_ICON_LEFT, FIELD_RIGHT, HERO_GAP)
        );
        assert_eq!(
            field_row_insets(Variant::Dropdown),
            (DROPDOWN_LEFT, DROPDOWN_RIGHT, DROPDOWN_GAP)
        );
        for variant in EVERY_VARIANT {
            assert_eq!(leading_icon_size(variant), LEADING_ICON);
        }
    }

    #[test]
    fn a_tuned_field_row_moves_the_overlay_icon_and_text_only() {
        let _look = tuned(&[
            (Metric::CommandBarIconLeft, 23.0),
            (Metric::CommandBarTextLeft, 53.0),
            (Metric::CommandBarIconSize, 13.0),
        ]);
        for variant in [Variant::Panel, Variant::Floating] {
            let (left, _, gap) = field_row_insets(variant);
            assert_eq!(left, 23.0);
            assert!((left + ICON_SLOT + gap + FIELD_TEXT_INSET - 53.0).abs() < 1e-4);
            assert_eq!(leading_icon_size(variant), 13.0);
        }
        assert_eq!(
            field_row_insets(Variant::Hero),
            (HERO_ICON_LEFT, FIELD_RIGHT, HERO_GAP)
        );
        assert_eq!(
            field_row_insets(Variant::Dropdown),
            (DROPDOWN_LEFT, DROPDOWN_RIGHT, DROPDOWN_GAP)
        );
        assert_eq!(leading_icon_size(Variant::Hero), LEADING_ICON);
        assert_eq!(leading_icon_size(Variant::Dropdown), LEADING_ICON);
    }

    #[test]
    fn a_text_edge_inside_the_icon_never_makes_a_negative_gap() {
        let _look = tuned(&[
            (Metric::CommandBarIconLeft, 40.0),
            (Metric::CommandBarTextLeft, 32.0),
        ]);
        assert_eq!(field_row_insets(Variant::Floating).2, 0.0);
    }

    #[test]
    fn a_tuned_command_bar_leaves_the_new_tab_bar_and_sidebar_dropdown_alone() {
        let _look = tuned(&COMMAND_BAR_LOOK);
        assert_eq!(field_row_height(Variant::Hero, false), 60.0);
        assert_eq!(field_row_height(Variant::Dropdown, false), 44.0);
        assert_eq!(field_font(Variant::Hero), 17.0);
        assert_eq!(field_font(Variant::Dropdown), 15.0);
        for variant in [Variant::Hero, Variant::Dropdown] {
            assert_eq!(row_height(variant), ROW_HEIGHT);
            assert_eq!(row_radius(variant), ROW_RADIUS);
            assert_eq!(row_font(variant), font_title());
        }
        assert_eq!(panel_radius(Variant::Hero), HERO_RADIUS);
        assert_eq!(panel_radius(Variant::Dropdown), DROPDOWN_RADIUS);
    }

    #[test]
    fn the_default_command_bar_shadow_and_divider_are_todays() {
        let _here = ardia_theme::theme_file::base_theme_here(None);
        for dark in [false, true] {
            let roles = ardia_theme::theme_file::base_roles(dark);
            for variant in EVERY_VARIANT {
                assert_eq!(
                    dialog_shadow(&roles, variant),
                    (DIALOG_SHADOW_Y, DIALOG_SHADOW_BLUR)
                );
                assert_eq!(command_divider(&roles, variant), None);
                let stock = gpui::red();
                assert_eq!(command_text(&roles, variant, stock), stock);
                assert_eq!(command_secondary_text(&roles, variant, stock), stock);
            }
        }
    }

    #[test]
    fn themed_command_bar_shadow_divider_and_text_reach_only_the_overlay() {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"commandBarDivider":"#0000001A","commandBarText":"#000000CC",
                "commandBarSecondaryText":"#00000054","commandBarShadowBlur":16,"commandBarShadowY":16},
                "dark":{"commandBarDivider":"#FFFFFF1A","commandBarText":"#FFFFFFCC",
                "commandBarSecondaryText":"#FFFFFF54","commandBarShadowBlur":16,"commandBarShadowY":16}}"##,
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        let _here = ardia_theme::theme_file::base_theme_here(file.roles);
        let stock = gpui::red();
        for dark in [false, true] {
            let roles = ardia_theme::theme_file::base_roles(dark);
            for variant in OVERLAY_VARIANTS.into_iter().filter(|v| v.overlay()) {
                assert_eq!(dialog_shadow(&roles, variant), (16.0, 16.0));
                assert_eq!(
                    command_divider(&roles, variant),
                    Some(hsla(roles.command_bar_divider))
                );
                assert_eq!(
                    command_text(&roles, variant, stock),
                    hsla(roles.command_bar_text)
                );
                assert_eq!(
                    command_secondary_text(&roles, variant, stock),
                    hsla(roles.command_bar_secondary_text)
                );
            }
            for variant in [Variant::Hero, Variant::Dropdown] {
                assert_eq!(
                    dialog_shadow(&roles, variant),
                    (DIALOG_SHADOW_Y, DIALOG_SHADOW_BLUR)
                );
                assert_eq!(command_divider(&roles, variant), None);
                assert_eq!(command_text(&roles, variant, stock), stock);
            }
        }
    }

    #[test]
    fn the_default_selection_hint_and_material_are_todays() {
        let _here = ardia_theme::theme_file::base_theme_here(None);
        let _look = untuned();
        for dark in [false, true] {
            let roles = ardia_theme::theme_file::base_roles(dark);
            let alpha = if dark {
                SELECTED_ALPHA_DARK
            } else {
                SELECTED_ALPHA_LIGHT
            };
            for variant in EVERY_VARIANT {
                assert_eq!(selected_alpha(&roles, variant), alpha);
                assert_eq!(command_selected_text(&roles, variant), None);
                assert_eq!(icon_tile(&roles, variant), None);
                assert_eq!(row_weight(variant), None);
                assert_eq!(divider_inset(variant), 0.0);
                assert!(!hint_in_field(variant));
                assert!(!open_tab_host(variant));
                assert_eq!(material_tint(&roles, variant, false), None);
                assert_eq!(
                    crate::omnibox::suggestion_limit(variant),
                    crate::omnibox::SUGGESTION_LIMIT
                );
            }
        }
    }

    fn selection_theme() -> ardia_theme::theme_file::ParsedTheme {
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"commandBarSelectedOpacity":0.62,"commandBarSelectedText":"#FFFFFF",
                "commandBarSelectedSecondaryText":"#FFFFFF99","commandBarIconTile":"#FFFFFF",
                "commandBarMaterialTint":"#F9F9F9D9","commandBarHintKey":"#0000000D"},
                "dark":{"commandBarSelectedOpacity":0.8,"commandBarSelectedText":"#FFFFFF",
                "commandBarIconTile":"#FFFFFF","commandBarMaterialTint":"#161616D9",
                "commandBarHintKey":"#FFFFFF14"}}"##,
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        file
    }

    #[test]
    fn themed_selection_and_material_reach_only_the_overlay() {
        let _here = ardia_theme::theme_file::base_theme_here(selection_theme().roles);
        let _look = untuned();
        for dark in [false, true] {
            let roles = ardia_theme::theme_file::base_roles(dark);
            let stock = if dark {
                SELECTED_ALPHA_DARK
            } else {
                SELECTED_ALPHA_LIGHT
            };
            for variant in OVERLAY_VARIANTS.into_iter().filter(|v| v.overlay()) {
                assert_eq!(
                    selected_alpha(&roles, variant),
                    if dark { 0.8 } else { 0.62 }
                );
                let white = hsla(RgbaColor::WHITE);
                let secondary = if dark {
                    white
                } else {
                    hsla(roles.command_bar_selected_secondary_text)
                };
                assert_eq!(
                    command_selected_text(&roles, variant),
                    Some((white, secondary))
                );
                assert_eq!(
                    icon_tile(&roles, variant),
                    Some((white, ICON_TILE, ICON_TILE_RADIUS))
                );
                assert_eq!(
                    material_tint(&roles, variant, false),
                    Some(hsla(roles.command_bar_material_tint))
                );
                assert_eq!(material_tint(&roles, variant, true), None);
            }
            for variant in [Variant::Hero, Variant::Dropdown] {
                assert_eq!(selected_alpha(&roles, variant), stock);
                assert_eq!(command_selected_text(&roles, variant), None);
                assert_eq!(icon_tile(&roles, variant), None);
                assert_eq!(material_tint(&roles, variant, false), None);
            }
        }
    }

    #[test]
    fn a_derived_selected_role_beats_the_power_up_tint_under_a_themed_opacity() {
        let _here = ardia_theme::theme_file::base_theme_here(selection_theme().roles);
        let _look = untuned();
        let power_up = RgbaColor::rgba8(0xF2, 0x9B, 0xBB, 1.0);
        let focus = RgbaColor::rgba8(0xD6, 0x8B, 0xAB, 1.0);
        for dark in [false, true] {
            let mut theme = ardia_theme::Theme::preset(
                ardia_theme::ThemeFamily::Preset(ardia_theme::ProfileColor::Pink),
                dark,
            );
            theme.power_up_color = Some(power_up);
            let stock = ardia_theme::tokens::roles(dark).command_bar_selected;
            for variant in [Variant::Panel, Variant::Floating] {
                theme.roles.command_bar_selected = focus;
                assert_eq!(selected_fill(&theme, variant), focus);
                theme.roles.command_bar_selected = stock;
                assert_eq!(
                    selected_fill(&theme, variant),
                    power_up.with_alpha(selected_alpha(&theme.roles, variant))
                );
            }
            theme.roles.command_bar_selected = stock;
            assert_eq!(
                selected_fill(&theme, Variant::Hero),
                theme.command_bar_selected()
            );
        }
    }

    #[test]
    fn reduce_transparency_is_off_until_the_system_turns_it_on() {
        assert!(!reduce_transparency());
        set_reduce_transparency(true);
        let on = reduce_transparency();
        set_reduce_transparency(false);
        assert!(on);
        assert!(!reduce_transparency());
    }

    #[test]
    fn tuned_row_extras_and_layout_keys_reach_only_the_overlay() {
        let mut problems = Vec::new();
        let mut doc = serde_json::Map::new();
        doc.insert(
            "layout".to_owned(),
            serde_json::json!({"commandBarHint": "field", "openTabLabel": "host"}),
        );
        doc.insert(
            "metrics".to_owned(),
            serde_json::json!({"commandBar": {"dividerInset": 9.5, "iconTile": 26,
                "iconTileRadius": 6, "rowWeight": 520, "maxRows": 5}}),
        );
        let look = ardia_theme::theme_look::parse_look("t.json", &doc, &mut problems);
        assert!(problems.is_empty(), "{problems:?}");
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(look),
        );
        let _look = TunedLook;
        let _here = ardia_theme::theme_file::base_theme_here(selection_theme().roles);
        let roles = ardia_theme::theme_file::base_roles(true);
        for variant in [Variant::Panel, Variant::Floating] {
            assert!(hint_in_field(variant));
            assert!(open_tab_host(variant));
            assert_eq!(divider_inset(variant), 9.5);
            assert_eq!(row_weight(variant), Some(FontWeight(500.0)));
            assert_eq!(crate::omnibox::suggestion_limit(variant), 5);
            assert_eq!(
                icon_tile(&roles, variant),
                Some((hsla(RgbaColor::WHITE), 26.0, 6.0))
            );
        }
        for variant in [Variant::Hero, Variant::Dropdown] {
            assert!(!hint_in_field(variant));
            assert!(!open_tab_host(variant));
            assert_eq!(divider_inset(variant), 0.0);
            assert_eq!(row_weight(variant), None);
            assert_eq!(
                crate::omnibox::suggestion_limit(variant),
                crate::omnibox::SUGGESTION_LIMIT
            );
        }
    }

    #[test]
    fn a_tab_hint_splits_into_its_label_and_key() {
        assert_eq!(
            split_tab_hint("Search Google  \u{21e5}".to_owned()),
            ("Search Google".to_owned(), true)
        );
        assert_eq!(
            split_tab_hint("Search Google\u{21e5}".to_owned()),
            ("Search Google".to_owned(), true)
        );
        assert_eq!(
            split_tab_hint("GitHub".to_owned()),
            ("GitHub".to_owned(), false)
        );
    }

    #[test]
    fn the_command_bar_footer_shows_unless_the_theme_hides_it() {
        let _look = untuned();
        assert!(footer_shown(Variant::Panel));
        assert!(footer_shown(Variant::Floating));
        assert!(footer_shown(Variant::Hero));
        assert!(!footer_shown(Variant::Dropdown));
        assert_eq!(bottom_height(Variant::Floating, 0.0), BOTTOM_HEIGHT);
        assert_eq!(bottom_height(Variant::Floating, 200.0), BOTTOM_HEIGHT);
        assert_eq!(bottom_height(Variant::Dropdown, 200.0), 0.0);
    }

    #[test]
    fn a_hidden_footer_leaves_only_the_padding_under_the_rows() {
        let mut problems = Vec::new();
        let mut doc = serde_json::Map::new();
        doc.insert(
            "layout".to_owned(),
            serde_json::json!({"hide": ["commandBarFooter"]}),
        );
        let look = ardia_theme::theme_look::parse_look("t.json", &doc, &mut problems);
        assert!(problems.is_empty(), "{problems:?}");
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(look),
        );
        let _look = TunedLook;
        assert!(!footer_shown(Variant::Floating));
        assert!(!footer_shown(Variant::Panel));
        assert!(footer_shown(Variant::Hero));
        assert_eq!(bottom_height(Variant::Floating, 0.0), 0.0);
        assert_eq!(bottom_height(Variant::Floating, 250.0), FOOTERLESS_BELOW);
        assert_eq!(
            bottom_height(Variant::Hero, 250.0),
            BOTTOM_HERO_HEIGHT + BOTTOM_HERO_BELOW
        );
    }

    #[test]
    fn the_go_button_steps_its_glass_like_the_old_app() {
        assert_eq!(GO_GLASS.rest, Some(GlassState::Lit));
        assert_eq!(GO_GLASS.lit, GlassState::Pressed);
        assert_eq!(GO_GLASS.pressed, Some(GlassState::Active));
    }
}
