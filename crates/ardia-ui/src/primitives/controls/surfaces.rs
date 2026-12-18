use crate::scale::px;
use ardia_theme::layout::panel;
use ardia_theme::tokens::{ShadowLevel, concentric, radius, shadow};
use gpui::{
    AnyElement, BoxShadow, Context, Div, ElementId, FontWeight, Hsla, IntoElement,
    LiquidGlassStyle, MouseButton, ParentElement, Render, SharedString, Styled, VisualEffect,
    VisualEffectBlending, VisualEffectState, Window, div, liquid_glass, point, prelude::*,
    visual_effect,
};

use super::BORDER_WIDTH;
use crate::look::Palette;
use crate::primitives::glass::GlassRole;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OverlayRoles {
    pub popover_shadow: Option<Hsla>,
    pub tooltip_fill: Option<Hsla>,
    pub tooltip_text: Option<Hsla>,
    pub loading_indicator: Option<Hsla>,
    pub hover_card_tile: Option<Hsla>,
    pub drag_shadow: Option<Hsla>,
    pub drag_shadow_blur: Option<f32>,
    pub peek_scrim: Option<Hsla>,
    pub peek_scrim_border: Option<Hsla>,
    pub small_window_field: Option<Hsla>,
    pub small_window_field_hover: Option<Hsla>,
    pub split_empty_fill: Option<Hsla>,
    pub switcher_fill: Option<Hsla>,
    pub switcher_text: Option<Hsla>,
    pub switcher_card: Option<Hsla>,
    pub download_row_hover: Option<Hsla>,
    pub focus_ring: Option<Hsla>,
    pub media_control: Option<Hsla>,
    pub ntp_card: Option<Hsla>,
    pub ntp_card_border: Option<Hsla>,
    pub ntp_text: Option<Hsla>,
    pub ntp_secondary_text: Option<Hsla>,
    pub selected_pill_fill: Option<Hsla>,
    pub selected_pill_stroke: Option<Hsla>,
    pub report_pill: Option<Hsla>,
    pub extension_popup_border: Option<Hsla>,
}

impl OverlayRoles {
    pub fn read(dark: bool) -> Self {
        use ardia_theme::theme_file::themed_role_for;
        let roles = ardia_theme::theme_file::base_roles(dark);
        let pick = |name: &str, color: ardia_theme::RgbaColor| {
            themed_role_for(name, dark).then(|| crate::primitives::theme_bridge::hsla(color))
        };
        OverlayRoles {
            popover_shadow: pick("popoverShadow", roles.popover_shadow),
            tooltip_fill: pick("tooltipPlainFill", roles.tooltip_plain_fill),
            tooltip_text: pick("tooltipPlainText", roles.tooltip_plain_text),
            loading_indicator: pick("loadingIndicator", roles.loading_indicator),
            hover_card_tile: pick("hoverCardTile", roles.hover_card_tile),
            drag_shadow: pick("dragShadow", roles.drag_shadow),
            drag_shadow_blur: themed_role_for("dragShadowBlur", dark)
                .then_some(roles.drag_shadow_blur),
            peek_scrim: pick("peekScrim", roles.peek_scrim),
            peek_scrim_border: pick("peekScrimBorder", roles.peek_scrim_border),
            small_window_field: pick("smallWindowField", roles.small_window_field),
            small_window_field_hover: pick("smallWindowFieldHover", roles.small_window_field_hover),
            split_empty_fill: pick("splitEmptyFill", roles.split_empty_fill),
            switcher_fill: pick("switcherFill", roles.switcher_fill),
            switcher_text: pick("switcherText", roles.switcher_text),
            switcher_card: pick("switcherCard", roles.switcher_card),
            download_row_hover: pick("downloadRowHover", roles.download_row_hover),
            focus_ring: pick("focusRing", roles.focus_ring),
            media_control: pick("mediaControl", roles.media_control),
            ntp_card: pick("ntpCard", roles.ntp_card),
            ntp_card_border: pick("ntpCardBorder", roles.ntp_card_border),
            ntp_text: pick("ntpText", roles.ntp_text),
            ntp_secondary_text: pick("ntpSecondaryText", roles.ntp_secondary_text),
            selected_pill_fill: pick("selectedPillFill", roles.selected_pill_fill),
            selected_pill_stroke: pick("selectedPillStroke", roles.selected_pill_stroke),
            report_pill: pick("reportPill", roles.report_pill),
            extension_popup_border: pick("extensionPopupBorder", roles.extension_popup_border),
        }
    }
}

thread_local! {
    static OVERLAY_ROLES: std::cell::Cell<[Option<(u64, OverlayRoles)>; 2]> = const { std::cell::Cell::new([None, None]) };
}

pub fn overlay_roles(dark: bool) -> OverlayRoles {
    let revision = ardia_theme::theme_file::revision();
    OVERLAY_ROLES.with(|kept| {
        let mut slots = kept.get();
        let slot = &mut slots[usize::from(dark)];
        match slot {
            Some((seen, roles)) if *seen == revision => *roles,
            _ => {
                let roles = OverlayRoles::read(dark);
                *slot = Some((revision, roles));
                kept.set(slots);
                roles
            }
        }
    })
}

pub fn shadow(color: Hsla, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

pub fn level_shadow(color: Hsla, level: &ShadowLevel) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(level.offset[0]), px(level.offset[1])),
        blur_radius: px(level.radius),
        spread_radius: px(0.),
        inset: false,
    }
}

pub fn tinted_shadows(color: Hsla, level: &ShadowLevel, dark: bool) -> Vec<BoxShadow> {
    vec![level_shadow(color.opacity(level.opacity(dark)), level)]
}

pub fn panel_shadows(p: &Palette) -> Vec<BoxShadow> {
    vec![level_shadow(
        overlay_roles(p.surface_dark)
            .popover_shadow
            .unwrap_or(p.popover_shadow),
        &shadow::POPOVER,
    )]
}

pub fn card_shadows(p: &Palette) -> Vec<BoxShadow> {
    vec![level_shadow(p.card_shadow, &shadow::POPOVER)]
}

pub fn contact_shadows(p: &Palette) -> Vec<BoxShadow> {
    crate::primitives::tokens::shadows(&shadow::CONTACT, p.dark)
}

pub fn floating_plate(side: f32, p: &Palette) -> gpui::Div {
    div()
        .flex_none()
        .size(px(side))
        .rounded_full()
        .bg(p.popover_fill)
        .border(px(crate::primitives::tokens::HAIRLINE))
        .border_color(p.popover_border)
        .shadow(contact_shadows(p))
        .flex()
        .items_center()
        .justify_center()
}

pub struct EmptyDrag;

impl Render for EmptyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub const POPOVER_BORDER: f32 = crate::primitives::tokens::hairline::PANEL;

pub(crate) fn theme_backdrop_layer(
    radius: f32,
    border: f32,
    p: &Palette,
) -> gpui::Stateful<VisualEffect> {
    let backdrop = p.theme_backdrop;
    visual_effect(backdrop.material)
        .id("theme-backdrop")
        .blending(VisualEffectBlending::WithinWindow)
        .state(VisualEffectState::Active)
        .emphasized(true)
        .appearance(backdrop.appearance)
        .layers(backdrop.layers)
        .absolute()
        .inset_0()
        .rounded(px(concentric(radius, border)))
}

pub fn popover_material(radius: f32, p: &Palette) -> [AnyElement; 1] {
    [theme_backdrop_layer(radius, POPOVER_BORDER, p).into_any_element()]
}

pub fn surface(glass: bool, radius: f32, p: &Palette) -> gpui::Div {
    if glass {
        div().rounded(px(radius))
    } else {
        div()
            .relative()
            .rounded(px(radius))
            .bg(p.theme_panel)
            .border(px(POPOVER_BORDER))
            .border_color(p.popover_border)
            .shadow(panel_shadows(p))
            .children(popover_material(radius, p))
    }
}

pub fn pill_surface(
    id: impl Into<ElementId>,
    glass: bool,
    height: f32,
    leading: f32,
    trailing: f32,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    let (hover, pressed) = (p.row_hover, p.toolbar_pressed);
    surface(glass, ardia_theme::tokens::capsule(height), p)
        .id(id)
        .h(px(height))
        .pl(px(leading))
        .pr(px(trailing))
        .when(!glass, |this| {
            this.hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
        })
}

pub type PagePanel = crate::content::web_slot::PageHoleShell<gpui::Stateful<gpui::Div>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelHits {
    Occlude,
    Hover,
    PassThrough,
}

#[derive(Clone, Copy)]
enum PanelGlass {
    Underlay,
    Surface,
}

fn panel_shell(
    id: impl Into<ElementId>,
    glass: bool,
    radius: f32,
    p: &Palette,
    hits: PanelHits,
    backing: PanelGlass,
) -> PagePanel {
    let shell = div()
        .id(id)
        .relative()
        .when(hits == PanelHits::Occlude, |this| this.occlude())
        .rounded(px(radius))
        .when(hits != PanelHits::PassThrough, |this| {
            this.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        });
    let shell = if glass {
        glass_backing(shell, radius, p, backing)
    } else {
        solid_backing(shell, radius, p)
    };
    crate::content::web_slot::page_hole_shell(shell, radius)
}

fn glass_backing(
    shell: gpui::Stateful<gpui::Div>,
    radius: f32,
    p: &Palette,
    backing: PanelGlass,
) -> gpui::Stateful<gpui::Div> {
    let shell = shell
        .shadow(crate::primitives::glass::glass_shadow(
            crate::primitives::glass::GlassShadowSize::Panel,
        ))
        .shadow_outside_only();
    match backing {
        PanelGlass::Surface => shell.glass_surface(gpui::GlassSurfaceStyle {
            tint: Some(p.glass_panel_tint),
            ..Default::default()
        }),
        PanelGlass::Underlay => shell.child(
            liquid_glass()
                .id(crate::primitives::glass::PANEL_GLASS_ID)
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .style(LiquidGlassStyle::Regular)
                .tint(gpui::Rgba::from(p.glass_panel_tint)),
        ),
    }
}

fn solid_backing(
    shell: gpui::Stateful<gpui::Div>,
    radius: f32,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    shell
        .bg(p.theme_panel)
        .border(px(POPOVER_BORDER))
        .border_color(p.popover_border)
        .shadow(panel_shadows(p))
        .children(popover_material(radius, p))
}

fn glass_panel(id: impl Into<ElementId>, glass: bool, radius: f32, p: &Palette) -> PagePanel {
    panel_shell(
        id,
        glass,
        radius,
        p,
        PanelHits::Occlude,
        PanelGlass::Underlay,
    )
}

impl Palette {
    fn role_panel(
        &self,
        id: impl Into<ElementId>,
        role: GlassRole,
        radius: f32,
        hits: PanelHits,
    ) -> PagePanel {
        let mut palette = *self;
        palette.glass_panel_tint = role.tint(self.glass_panel_tint);
        panel_shell(id, self.glass, radius, &palette, hits, PanelGlass::Underlay)
    }

    pub(crate) fn popover_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        glass_panel(id, self.glass, radius, self)
    }

    pub(crate) fn solid_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        glass_panel(id, false, radius, self)
    }

    pub(crate) fn sheet_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        self.role_panel(id, GlassRole::Sheet, radius, PanelHits::Occlude)
    }

    pub(crate) fn passive_command_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        self.role_panel(id, GlassRole::Command, radius, PanelHits::PassThrough)
    }

    pub(crate) fn passive_control_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        self.role_panel(id, GlassRole::Control, radius, PanelHits::PassThrough)
    }

    pub(crate) fn command_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        self.role_panel(id, GlassRole::Command, radius, PanelHits::Occlude)
    }

    pub(crate) fn control_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        self.role_panel(id, GlassRole::Control, radius, PanelHits::Occlude)
    }

    pub(crate) fn hover_panel(&self, id: impl Into<ElementId>, radius: f32) -> PagePanel {
        panel_shell(
            id,
            self.glass,
            radius,
            self,
            PanelHits::Hover,
            PanelGlass::Underlay,
        )
    }

    pub(crate) fn sidebar_hover_panel(
        &self,
        shell: gpui::Stateful<gpui::Div>,
        radius: f32,
        sidebar_backdrop: impl FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>,
    ) -> gpui::Stateful<gpui::Div> {
        let shell = shell.relative().rounded(px(radius));
        if self.glass {
            glass_backing(shell, radius, self, PanelGlass::Surface)
        } else {
            sidebar_backdrop(shell)
        }
    }
}

pub(super) fn border_layer(color: Hsla, width: f32, corner: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(corner))
        .border(px(width))
        .border_color(color)
}

pub(crate) fn selection_frame<E: Styled + ParentElement>(
    element: E,
    selected: bool,
    corner: f32,
    edge: Hsla,
) -> E {
    element
        .rounded(px(corner))
        .border(px(BORDER_WIDTH))
        .border_color(edge)
        .children(
            selected.then(|| border_layer(edge, BORDER_WIDTH, concentric(corner, BORDER_WIDTH))),
        )
}

pub fn popover(id: impl Into<ElementId>, glass: bool, width: f32, p: &Palette) -> PagePanel {
    menu_layout(glass_panel(id, glass, radius::card(), p), width, p)
}

pub fn surface_popover(
    id: impl Into<ElementId>,
    glass: bool,
    width: f32,
    p: &Palette,
) -> PagePanel {
    menu_layout(
        panel_shell(
            id,
            glass,
            radius::card(),
            p,
            PanelHits::Occlude,
            PanelGlass::Surface,
        ),
        width,
        p,
    )
}

fn menu_layout(shell: PagePanel, width: f32, p: &Palette) -> PagePanel {
    shell
        .w(px(width))
        .flex()
        .flex_col()
        .py(px(panel::LIST_PADDING))
        .text_color(p.text)
}

pub fn separator(p: &Palette) -> impl IntoElement {
    div()
        .mx(px(panel::INSET))
        .my(px(panel::SEPARATOR_GAP))
        .h(px(crate::primitives::tokens::border::DIVIDER))
        .bg(p.divider)
}

#[derive(IntoElement)]
pub struct SectionLabel {
    text: SharedString,
    inset: f32,
    top: f32,
    bottom: f32,
    accessory: Option<gpui::AnyElement>,
    p: Palette,
}

pub fn section_label(text: impl Into<SharedString>, p: &Palette) -> SectionLabel {
    SectionLabel {
        text: crate::i18n::shared(text.into()),
        inset: panel::INSET,
        top: 6.,
        bottom: 4.,
        accessory: None,
        p: *p,
    }
}

impl SectionLabel {
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    pub fn spacing(mut self, top: f32, bottom: f32) -> Self {
        self.top = top;
        self.bottom = bottom;
        self
    }

    pub fn accessory(mut self, accessory: impl IntoElement) -> Self {
        self.accessory = Some(accessory.into_any_element());
        self
    }
}

impl RenderOnce for SectionLabel {
    fn render(self, _: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        div()
            .px(px(self.inset))
            .pt(px(self.top))
            .pb(px(self.bottom))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ardia_theme::tokens::space::S))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(crate::primitives::tokens::type_size::caption()))
                    .line_height(px(crate::primitives::tokens::line_height::caption()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.p.text_secondary)
                    .child(self.text),
            )
            .children(self.accessory)
    }
}

pub const TOOLTIP_PAD_X: f32 = 6.5;
pub const TOOLTIP_PAD_Y: f32 = 5.;
pub const TOOLTIP_RING: f32 = 0.5;
pub fn tooltip_text() -> f32 {
    crate::primitives::tokens::type_size::small()
}

pub fn tooltip_above_plate_raw(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    let radius = ardia_theme::tokens::radius::badge();
    div()
        .p(px(TOOLTIP_RING))
        .rounded(px(radius + TOOLTIP_RING))
        .border(px(TOOLTIP_RING))
        .border_color(p.tooltip_ring)
        .shadow(contact_shadows(p))
        .child(
            div()
                .px(px(TOOLTIP_PAD_X))
                .py(px(TOOLTIP_PAD_Y))
                .rounded(px(radius))
                .bg(p.tooltip_fill)
                .border(px(1.))
                .border_color(p.panel_border)
                .text_size(px(tooltip_text()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.tooltip_text)
                .whitespace_nowrap()
                .child(text.into()),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardTone {
    Page,
    Neutral,
    Theme,
}

pub fn card_surface<E: Styled>(element: E, tone: CardTone, p: &Palette) -> E {
    let fill = match tone {
        CardTone::Neutral => p.panel,
        CardTone::Page => p.card,
        CardTone::Theme => p.theme_panel,
    };
    element
        .bg(fill)
        .border(px(0.5))
        .border_color(p.panel_border)
        .shadow(card_shadows(p))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverCardLayout {
    Row,
    Column,
}

pub fn animated_hover_card(
    p: &Palette,
    layout: HoverCardLayout,
    scale: f32,
    opacity: f32,
) -> gpui::Div {
    hover_card_frame(div(), p, layout, scale, opacity)
}

pub fn hover_card_frame<E: Styled>(
    element: E,
    p: &Palette,
    layout: HoverCardLayout,
    scale: f32,
    opacity: f32,
) -> E {
    use ardia_theme::tokens::space;
    let card = card_surface(element.rounded(px(radius::card())), CardTone::Neutral, p)
        .relative()
        .scale(scale)
        .opacity(opacity)
        .flex();
    match layout {
        HoverCardLayout::Row => card.items_center().px(px(space::ML)).gap(px(space::ML)),
        HoverCardLayout::Column => card.flex_col().p(px(space::L)).gap(px(space::L)),
    }
}

pub fn hover_card(p: &Palette) -> gpui::Div {
    card_surface(div().rounded(px(radius::card())), CardTone::Neutral, p)
}

pub(crate) fn theme_panel_fill(treatment: &ardia_theme::WindowTreatment) -> gpui::Hsla {
    let size = crate::primitives::theme_bridge::NOMINAL_BACKDROP_SIZE;
    crate::window::backdrop_fallback::FallbackBackdrop {
        spec: crate::primitives::theme_bridge::backdrop_spec(treatment, true),
        gradients: crate::primitives::theme_bridge::backdrop_gradients(treatment, size),
        active: true,
    }
    .color_at([size[0] / 2.0, size[1] / 2.0], size)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unthemed_overlay_roles_are_all_unset() {
        let _base = ardia_theme::theme_file::base_theme_here(None);
        assert_eq!(overlay_roles(false), OverlayRoles::default());
        assert_eq!(overlay_roles(true), OverlayRoles::default());
    }

    #[test]
    fn tinted_shadows_scale_the_tint_by_the_level_for_each_appearance() {
        let state = crate::mock::fresh_state();
        for appearance in [gpui::WindowAppearance::Dark, gpui::WindowAppearance::Light] {
            let p = crate::look::Look::new(&state, "missing", appearance).p;
            let glow = tinted_shadows(p.mark, &shadow::TILE_GLOW, p.dark);
            assert_eq!(glow.len(), 1);
            assert_eq!(
                glow[0].color,
                p.mark.opacity(shadow::TILE_GLOW.opacity(p.dark))
            );
            assert_eq!(
                glow[0].offset,
                point(px(0.), px(shadow::TILE_GLOW.offset[1]))
            );
            assert_eq!(glow[0].blur_radius, px(shadow::TILE_GLOW.radius));
        }
        assert_eq!(shadow::TILE_GLOW.opacity(true), 0.15);
        assert_eq!(shadow::TILE_GLOW.opacity(false), 0.12);
        assert_eq!(
            (shadow::TILE_GLOW.radius, shadow::TILE_GLOW.offset),
            (3.0, [0.0, 0.5])
        );
    }
}
