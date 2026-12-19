use super::*;

pub(super) fn themed_overlay_role(variant: Variant, name: &str, dark: bool) -> bool {
    variant.overlay() && ardia_theme::theme_file::themed_role_for(name, dark)
}

pub(super) fn command_text(roles: &ardia_theme::ColorRoles, variant: Variant, stock: Hsla) -> Hsla {
    if themed_overlay_role(variant, "commandBarText", roles.dark) {
        hsla(roles.command_bar_text)
    } else {
        stock
    }
}

pub(super) fn command_secondary_text(
    roles: &ardia_theme::ColorRoles,
    variant: Variant,
    stock: Hsla,
) -> Hsla {
    if themed_overlay_role(variant, "commandBarSecondaryText", roles.dark) {
        hsla(roles.command_bar_secondary_text)
    } else {
        stock
    }
}

pub(super) fn command_divider(roles: &ardia_theme::ColorRoles, variant: Variant) -> Option<Hsla> {
    (variant.overlay() && roles.command_bar_divider.a > 0.0)
        .then(|| hsla(roles.command_bar_divider))
}

pub(super) fn command_selected_text(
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
    variant.overlay()
        && ardia_theme::theme_look::layout_options().command_bar_hint
            == ardia_theme::theme_look::CommandBarHint::Field
}

pub fn open_tab_host(variant: Variant) -> bool {
    variant.overlay()
        && ardia_theme::theme_look::layout_options().open_tab_label
            == ardia_theme::theme_look::OpenTabLabel::Host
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
        .unwrap_or_else(ardia_theme::tokens::radius::control)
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
        Variant::Dropdown => ardia_theme::tokens::radius::card(),
        _ => variant
            .tuned(Metric::CommandBarRadius)
            .unwrap_or(HERO_RADIUS),
    }
}

pub(super) fn selected_fill(theme: &ardia_theme::Theme, variant: Variant) -> RgbaColor {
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
