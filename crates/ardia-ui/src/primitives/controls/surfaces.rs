use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::scale::px;
use crate::sidebar::motion_clock;
use ardia_theme::layout::panel;
use ardia_theme::theme_look::{Metric, metric};
use ardia_theme::tokens::concentric;
use gpui::{
    AnyElement, AnyView, App, BoxShadow, Context, ElementId, FontWeight, Hsla, IntoElement,
    LiquidGlassStyle, MouseButton, ParentElement, Render, SharedString, Styled, VisualEffect,
    VisualEffectBlending, VisualEffectMaterial, VisualEffectState, Window, div, liquid_glass,
    point, prelude::*, visual_effect,
};

use crate::look::Palette;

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
    static OVERLAY_ROLES: Cell<[Option<(u64, OverlayRoles)>; 2]> = const { Cell::new([None, None]) };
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

pub const POPOVER_SHADOW_Y: f32 = 8.;
pub const POPOVER_SHADOW_RADIUS: f32 = 18.;

pub fn panel_shadows(p: &Palette) -> Vec<BoxShadow> {
    vec![shadow(
        overlay_roles(p.surface_dark)
            .popover_shadow
            .unwrap_or(p.popover_shadow),
        POPOVER_SHADOW_Y,
        POPOVER_SHADOW_RADIUS,
    )]
}

pub struct EmptyDrag;

impl Render for EmptyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub const NATIVE_TOOLTIP_DELAY: Duration = Duration::from_millis(1530);
pub const NATIVE_TOOLTIP_WARM_DELAY: Duration = Duration::from_millis(270);
pub const GPUI_TOOLTIP_DELAY: Duration = Duration::from_millis(500);
pub const TOOLTIP_WARM_WINDOW: Duration = Duration::from_millis(1000);
pub const NATIVE_TOOLTIP_HEIGHT: f32 = 20.;
pub const NATIVE_TOOLTIP_PAD_X: f32 = 6.;
pub const NATIVE_TOOLTIP_RADIUS: f32 = 5.;
pub const NATIVE_TOOLTIP_TEXT: f32 = 11.;
pub const NATIVE_TOOLTIP_DROP: f32 = 19.;
pub const GPUI_TOOLTIP_NUDGE: f32 = 1.;
pub const NATIVE_TOOLTIP_FILL_DARK: u32 = 0x4a4a49;
pub const NATIVE_TOOLTIP_FILL_LIGHT: u32 = 0xe7e7e6;
pub const NATIVE_TOOLTIP_TEXT_DARK: u32 = 0xededec;
pub const NATIVE_TOOLTIP_TEXT_LIGHT: u32 = 0x464645;

thread_local! {
    static LAST_TOOLTIP_SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
    static ACTIVE_TOOLTIPS: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipLook {
    pub delay: Option<Duration>,
    pub fade: Duration,
    pub text: f32,
    pub max_width: Option<f32>,
    pub radius: f32,
    pub padding: f32,
    pub padding_y: Option<f32>,
    pub pointer_radius: f32,
}

impl TooltipLook {
    pub const NATIVE: TooltipLook = TooltipLook {
        delay: None,
        fade: Duration::ZERO,
        text: NATIVE_TOOLTIP_TEXT,
        max_width: None,
        radius: NATIVE_TOOLTIP_RADIUS,
        padding: NATIVE_TOOLTIP_PAD_X,
        padding_y: None,
        pointer_radius: NATIVE_TOOLTIP_RADIUS,
    };

    pub fn from_metrics(metric: impl Fn(Metric) -> Option<f32>) -> Self {
        let seconds = |which| {
            metric(which)
                .filter(|seconds: &f32| seconds.is_finite() && *seconds >= 0.)
                .map(Duration::from_secs_f32)
        };
        let radius = metric(Metric::TooltipRadius).unwrap_or(NATIVE_TOOLTIP_RADIUS);
        TooltipLook {
            delay: seconds(Metric::TooltipDelay),
            fade: seconds(Metric::TooltipFade).unwrap_or(Duration::ZERO),
            text: metric(Metric::TooltipText).unwrap_or(NATIVE_TOOLTIP_TEXT),
            max_width: metric(Metric::TooltipMaxWidth),
            radius,
            padding: metric(Metric::TooltipPadding).unwrap_or(NATIVE_TOOLTIP_PAD_X),
            padding_y: metric(Metric::TooltipPaddingY),
            pointer_radius: metric(Metric::TooltipPointerRadius).unwrap_or(radius),
        }
    }

    pub fn current() -> Self {
        TooltipLook::from_metrics(metric)
    }

    pub fn is_native(&self) -> bool {
        *self == TooltipLook::NATIVE
    }

    pub fn wanted(&self, warm: bool) -> Duration {
        match (self.delay, warm) {
            (None, false) => NATIVE_TOOLTIP_DELAY,
            (None, true) => NATIVE_TOOLTIP_WARM_DELAY,
            (Some(delay), false) => delay,
            (Some(delay), true) => delay.min(NATIVE_TOOLTIP_WARM_DELAY),
        }
    }

    pub fn show_delay(&self) -> Duration {
        self.delay
            .map_or(GPUI_TOOLTIP_DELAY, |delay| delay.min(GPUI_TOOLTIP_DELAY))
    }

    pub fn opacity(&self, since_shown: Duration, jump: bool) -> f32 {
        if jump || self.fade.is_zero() {
            return 1.;
        }
        let t = (since_shown.as_secs_f32() / self.fade.as_secs_f32()).clamp(0., 1.);
        1. - (1. - t) * (1. - t)
    }
}

pub fn tooltip_show_delay() -> Duration {
    TooltipLook::current().show_delay()
}

pub fn tooltip_is_warm(last_shown: Option<Instant>, now: Instant) -> bool {
    last_shown.is_some_and(|at| now.saturating_duration_since(at) <= TOOLTIP_WARM_WINDOW)
}

pub fn tooltip_reveal_after(last_shown: Option<Instant>, now: Instant) -> Duration {
    tooltip_reveal_after_for(&TooltipLook::NATIVE, last_shown, now)
}

pub fn tooltip_reveal_after_for(
    look: &TooltipLook,
    last_shown: Option<Instant>,
    now: Instant,
) -> Duration {
    look.wanted(tooltip_is_warm(last_shown, now))
        .saturating_sub(look.show_delay())
}

pub fn native_tooltip_colors(dark: bool) -> (Hsla, Hsla) {
    if dark {
        (
            gpui::rgb(NATIVE_TOOLTIP_FILL_DARK).into(),
            gpui::rgb(NATIVE_TOOLTIP_TEXT_DARK).into(),
        )
    } else {
        (
            gpui::rgb(NATIVE_TOOLTIP_FILL_LIGHT).into(),
            gpui::rgb(NATIVE_TOOLTIP_TEXT_LIGHT).into(),
        )
    }
}

pub fn tooltip_card_shadow(dark: bool) -> Hsla {
    overlay_roles(dark)
        .popover_shadow
        .unwrap_or_else(|| gpui::black().opacity(TOOLTIP_CARD_SHADOW))
}

pub fn tooltip_card_shadows(dark: bool) -> std::rc::Rc<[BoxShadow]> {
    std::rc::Rc::from([shadow(
        tooltip_card_shadow(dark),
        TOOLTIP_SHADOW_Y,
        TOOLTIP_SHADOW_RADIUS,
    )])
}

pub const TOOLTIP_SURFACE: &str = "tooltip-surface";

pub fn pointer_corners(
    bounds: gpui::Bounds<gpui::Pixels>,
    pointer: gpui::Point<gpui::Pixels>,
    radius: f32,
    pointer_radius: f32,
) -> gpui::Corners<gpui::Pixels> {
    let mut corners = gpui::Corners::all(px(radius));
    let centre = bounds.center();
    let nearest = match (pointer.x <= centre.x, pointer.y <= centre.y) {
        (true, true) => &mut corners.top_left,
        (false, true) => &mut corners.top_right,
        (true, false) => &mut corners.bottom_left,
        (false, false) => &mut corners.bottom_right,
    };
    *nearest = px(pointer_radius);
    corners.clamp_radii_for_quad_size(bounds.size)
}

fn tooltip_surface(view: &TooltipView) -> gpui::Div {
    let shadows = std::rc::Rc::clone(&view.shadows);
    let (fill, radius, pointer_radius) = (view.fill, view.look.radius, view.look.pointer_radius);
    div()
        .debug_selector(|| TOOLTIP_SURFACE.into())
        .absolute()
        .inset_0()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let corners =
                        pointer_corners(bounds, window.mouse_position(), radius, pointer_radius);
                    crate::primitives::outer_glow::paint_outer_glow_corners(
                        window, bounds, corners, &shadows,
                    );
                    window.paint_quad(gpui::fill(bounds, fill).corner_radii(corners));
                },
            )
            .absolute()
            .inset_0(),
        )
}

pub fn tooltip_colors(dark: bool) -> (Hsla, Hsla) {
    let (fill, text) = native_tooltip_colors(dark);
    let roles = overlay_roles(dark);
    (
        roles.tooltip_fill.unwrap_or(fill),
        roles.tooltip_text.unwrap_or(text),
    )
}

pub const TOOLTIP_CARD_SHADOW: f32 = 0.16;
pub const TOOLTIP_PLATE: &str = "tooltip-plate";
pub const TOOLTIP_DETAIL: &str = "tooltip-detail";
pub const TOOLTIP_DETAIL_LINE_HEIGHT: f32 = 1.25;
pub const TOOLTIP_DETAIL_OPACITY: f32 = 0.62;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlainTooltipInks {
    pub fill: Hsla,
    pub text: Hsla,
    pub detail: Hsla,
}

pub fn plain_tooltip_colors(p: &Palette) -> (Hsla, Hsla, Hsla) {
    match p.space_tooltip {
        Some(inks) => (inks.fill, inks.text, inks.detail),
        None => {
            let (fill, text) = tooltip_colors(p.surface_dark);
            (fill, text, text.opacity(TOOLTIP_DETAIL_OPACITY))
        }
    }
}

pub struct TooltipView {
    text: SharedString,
    detail: Option<SharedString>,
    fill: Hsla,
    color: Hsla,
    detail_color: Hsla,
    shadows: std::rc::Rc<[BoxShadow]>,
    look: TooltipLook,
    glass: bool,
    glass_tint: Hsla,
    reveal_at: Instant,
    shown_at: Option<Instant>,
    warm: bool,
    waiting: bool,
    was_shown: bool,
}

impl TooltipView {
    pub fn new(text: SharedString, dark: bool) -> Self {
        Self::with_glass(text, dark, false, gpui::transparent_black())
    }

    pub fn with_glass(text: SharedString, dark: bool, glass: bool, glass_tint: Hsla) -> Self {
        Self::with_glass_raw(crate::i18n::shared(text), dark, glass, glass_tint)
    }

    pub fn with_glass_raw(text: SharedString, dark: bool, glass: bool, glass_tint: Hsla) -> Self {
        let now = motion_clock::now();
        let look = TooltipLook::current();
        let (fill, color) = tooltip_colors(dark);
        let warm_stamp = if ACTIVE_TOOLTIPS.with(Cell::get) > 0 {
            Some(now)
        } else {
            LAST_TOOLTIP_SHOWN.with(Cell::get)
        };
        let wait = tooltip_reveal_after_for(&look, warm_stamp, now);
        TooltipView {
            text,
            detail: None,
            fill,
            color,
            detail_color: color.opacity(TOOLTIP_DETAIL_OPACITY),
            shadows: tooltip_card_shadows(dark),
            look,
            glass,
            glass_tint,
            reveal_at: now + wait,
            shown_at: None,
            warm: tooltip_is_warm(warm_stamp, now),
            waiting: false,
            was_shown: false,
        }
    }

    pub fn with_detail(mut self, detail: SharedString) -> Self {
        self.detail = Some(detail);
        self
    }

    pub fn tinted(mut self, (fill, color, detail): (Hsla, Hsla, Hsla)) -> Self {
        self.fill = fill;
        self.color = color;
        self.detail_color = detail;
        self
    }

    fn one_line(&self) -> SharedString {
        match &self.detail {
            Some(detail) => format!("{}\n{detail}", self.text).into(),
            None => self.text.clone(),
        }
    }
}

impl Drop for TooltipView {
    fn drop(&mut self) {
        if self.was_shown {
            let _ = ACTIVE_TOOLTIPS.try_with(|active| active.set(active.get().saturating_sub(1)));
            let _ = LAST_TOOLTIP_SHOWN.try_with(|last| last.set(Some(motion_clock::now())));
        }
    }
}

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = motion_clock::now();
        let shown = now >= self.reveal_at;
        if shown {
            if !self.was_shown {
                self.was_shown = true;
                ACTIVE_TOOLTIPS.with(|active| active.set(active.get().saturating_add(1)));
            }
            LAST_TOOLTIP_SHOWN.with(|last| last.set(Some(now)));
        } else if !self.waiting {
            self.waiting = true;
            let reveal_at = self.reveal_at;
            cx.spawn(async move |this, cx| {
                motion_clock::sleep_until(cx.background_executor().clone(), reveal_at).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        if self.look.is_native() {
            return native_tooltip_plate(self, shown).into_any_element();
        }
        let opacity = if shown {
            let shown_at = *self.shown_at.get_or_insert(now);
            self.look.opacity(
                now.saturating_duration_since(shown_at),
                self.warm || cx.reduce_motion(),
            )
        } else {
            0.
        };
        if shown && opacity < 1. {
            window.request_animation_frame();
        }
        card_tooltip_plate(self, shown, opacity).into_any_element()
    }
}

fn native_tooltip_plate(view: &TooltipView, shown: bool) -> gpui::Div {
    div()
        .pt(px(NATIVE_TOOLTIP_DROP - GPUI_TOOLTIP_NUDGE))
        .when(!shown, |this| this.opacity(0.))
        .child(
            div()
                .debug_selector(|| TOOLTIP_PLATE.into())
                .relative()
                .h(px(NATIVE_TOOLTIP_HEIGHT))
                .px(px(NATIVE_TOOLTIP_PAD_X))
                .flex()
                .items_center()
                .rounded(px(NATIVE_TOOLTIP_RADIUS))
                .when(shown, |this| {
                    this.child(crate::content::web_slot::page_hole(NATIVE_TOOLTIP_RADIUS))
                })
                .when_else(
                    view.glass && shown,
                    |this| {
                        this.child(
                            crate::primitives::glass::liquid_glass_shell(
                                NATIVE_TOOLTIP_RADIUS,
                                view.glass_tint,
                            )
                            .absolute()
                            .inset_0(),
                        )
                    },
                    |this| this.bg(view.fill),
                )
                .text_size(px(NATIVE_TOOLTIP_TEXT))
                .text_color(view.color)
                .whitespace_nowrap()
                .child(view.one_line()),
        )
}

fn card_tooltip_lines(view: &TooltipView, detail: &SharedString, wraps: bool) -> gpui::Div {
    let line = |text: SharedString| {
        div()
            .when(wraps, |this| this.min_w(px(0.)))
            .when(!wraps, |this| this.whitespace_nowrap())
            .child(text)
    };
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .line_height(gpui::relative(TOOLTIP_DETAIL_LINE_HEIGHT))
        .child(
            line(view.text.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_color(view.color),
        )
        .child(
            line(detail.clone())
                .debug_selector(|| TOOLTIP_DETAIL.into())
                .font_weight(FontWeight::NORMAL)
                .text_color(view.detail_color),
        )
}

fn card_tooltip_plate(view: &TooltipView, shown: bool, opacity: f32) -> gpui::Div {
    let look = view.look;
    let line = (NATIVE_TOOLTIP_HEIGHT - NATIVE_TOOLTIP_TEXT).max(0.) + look.text;
    let vertical = ((look.padding * 2. + line).max(NATIVE_TOOLTIP_HEIGHT) - line) / 2.;
    let padding_y = look
        .padding_y
        .unwrap_or_else(|| vertical.min(look.padding / 2.));
    div()
        .pt(px(NATIVE_TOOLTIP_DROP - GPUI_TOOLTIP_NUDGE))
        .opacity(opacity)
        .child(
            div()
                .debug_selector(|| TOOLTIP_PLATE.into())
                .min_h(px(NATIVE_TOOLTIP_HEIGHT))
                .px(px(look.padding))
                .relative()
                .py(px(padding_y))
                .flex()
                .items_center()
                .rounded(px(look.radius))
                .when(shown, |this| {
                    this.child(crate::content::web_slot::page_hole(look.radius))
                })
                .child(tooltip_surface(view))
                .text_size(px(look.text))
                .text_color(view.color)
                .map(|this| match (look.max_width, &view.detail) {
                    (Some(width), Some(detail)) => this
                        .max_w(px(width))
                        .child(card_tooltip_lines(view, detail, true)),
                    (None, Some(detail)) => this.child(card_tooltip_lines(view, detail, false)),
                    (Some(width), None) => this
                        .max_w(px(width))
                        .child(div().min_w(px(0.)).child(view.text.clone())),
                    (None, None) => this.whitespace_nowrap().child(view.text.clone()),
                }),
        )
}

pub fn tooltip(
    text: SharedString,
    p: &Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    gpui::set_tooltip_show_delay_source(tooltip_show_delay);
    let dark = p.surface_dark;
    let glass = p.glass;
    let glass_tint = p.glass_panel_tint;
    let space = p.space_tooltip;
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| {
            space_tinted(
                TooltipView::with_glass(text, dark, glass, glass_tint),
                space,
            )
        })
        .into()
    }
}

fn space_tinted(view: TooltipView, space: Option<PlainTooltipInks>) -> TooltipView {
    match space {
        Some(inks) => view.tinted((inks.fill, inks.text, inks.detail)),
        None => view,
    }
}

pub fn tooltip_with_detail(
    title: SharedString,
    detail: SharedString,
    p: &Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    gpui::set_tooltip_show_delay_source(tooltip_show_delay);
    let dark = p.surface_dark;
    let glass = p.glass;
    let glass_tint = p.glass_panel_tint;
    let colors = plain_tooltip_colors(p);
    let detail = crate::i18n::shared(detail);
    move |_, cx| {
        let (title, detail) = (title.clone(), detail.clone());
        cx.new(|_| {
            TooltipView::with_glass_raw(title, dark, glass, glass_tint)
                .with_detail(detail)
                .tinted(colors)
        })
        .into()
    }
}

pub fn tooltip_raw(
    text: SharedString,
    p: &Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    gpui::set_tooltip_show_delay_source(tooltip_show_delay);
    let dark = p.surface_dark;
    let glass = p.glass;
    let glass_tint = p.glass_panel_tint;
    let space = p.space_tooltip;
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| {
            space_tinted(
                TooltipView::with_glass_raw(text, dark, glass, glass_tint),
                space,
            )
        })
        .into()
    }
}

pub const POPOVER_MATERIAL: VisualEffectMaterial = VisualEffectMaterial::Menu;
pub const POPOVER_BORDER: f32 = 0.5;

pub fn material_layer(
    material: VisualEffectMaterial,
    radius: f32,
    border: f32,
    dark: bool,
) -> VisualEffect {
    visual_effect(material)
        .blending(VisualEffectBlending::WithinWindow)
        .state(VisualEffectState::Active)
        .appearance(crate::primitives::theme_bridge::backdrop_appearance(dark))
        .absolute()
        .inset_0()
        .rounded(px(concentric(radius, border)))
}

pub fn sheet_effect(dark: bool) -> VisualEffect {
    visual_effect(VisualEffectMaterial::Sheet)
        .blending(VisualEffectBlending::WithinWindow)
        .appearance(crate::primitives::theme_bridge::backdrop_appearance(dark))
}

pub fn popover_tint(dark: bool) -> Hsla {
    crate::primitives::theme_bridge::hsla(ardia_theme::theme_file::base_roles(dark).popover_tint)
}

pub fn popover_material(radius: f32, p: &Palette) -> [AnyElement; 2] {
    [
        material_layer(POPOVER_MATERIAL, radius, POPOVER_BORDER, p.surface_dark).into_any_element(),
        div()
            .absolute()
            .inset_0()
            .rounded(px(concentric(radius, POPOVER_BORDER)))
            .bg(popover_tint(p.surface_dark))
            .into_any_element(),
    ]
}

pub fn popover_triangle_material(corners: [[f32; 2]; 3], dark: bool) -> VisualEffect {
    material_layer(POPOVER_MATERIAL, 0., 0., dark).triangle(corners)
}

pub fn panel_triangle_glass(corners: [[f32; 2]; 3], p: &Palette) -> impl IntoElement {
    liquid_glass()
        .absolute()
        .inset_0()
        .style(LiquidGlassStyle::Regular)
        .tint(gpui::Rgba::from(p.glass_panel_tint))
        .triangle(corners)
}

pub fn surface(glass: bool, radius: f32, p: &Palette) -> gpui::Div {
    if glass {
        div().rounded(px(radius))
    } else {
        div()
            .rounded(px(radius))
            .bg(p.popover_fill)
            .border(px(POPOVER_BORDER))
            .border_color(p.popover_border)
            .shadow(panel_shadows(p))
            .children(popover_material(radius, p))
    }
}

pub type PagePanel = crate::content::web_slot::PageHoleShell<gpui::Stateful<gpui::Div>>;

fn panel_shell(
    id: impl Into<ElementId>,
    glass: bool,
    radius: f32,
    p: &Palette,
    occlude: bool,
) -> PagePanel {
    let shell = div()
        .id(id)
        .relative()
        .when(occlude, |this| this.occlude())
        .rounded(px(radius))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
    let shell = if glass {
        shell
            .shadow(crate::primitives::glass::glass_shadow(
                crate::primitives::glass::GlassShadowSize::Panel,
            ))
            .shadow_outside_only()
            .child(
                liquid_glass()
                    .id(crate::primitives::glass::PANEL_GLASS_ID)
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .style(LiquidGlassStyle::Regular)
                    .tint(gpui::Rgba::from(p.glass_panel_tint)),
            )
    } else {
        shell
            .bg(p.popover_fill)
            .border(px(POPOVER_BORDER))
            .border_color(p.popover_border)
            .shadow(panel_shadows(p))
            .children(popover_material(radius, p))
    };
    crate::content::web_slot::page_hole_shell(shell, radius)
}

pub fn glass_panel(id: impl Into<ElementId>, glass: bool, radius: f32, p: &Palette) -> PagePanel {
    panel_shell(id, glass, radius, p, true)
}

pub fn hover_glass_panel(
    id: impl Into<ElementId>,
    glass: bool,
    radius: f32,
    p: &Palette,
) -> PagePanel {
    panel_shell(id, glass, radius, p, false)
}

pub fn popover(id: impl Into<ElementId>, glass: bool, width: f32, p: &Palette) -> PagePanel {
    glass_panel(id, glass, ardia_theme::tokens::radius::panel(), p)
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
        .h(px(0.5))
        .bg(p.divider)
}

pub fn section_label(text: impl Into<SharedString>, p: &Palette) -> impl IntoElement {
    div()
        .px(px(panel::INSET))
        .pt(px(6.))
        .pb(px(4.))
        .text_size(px(crate::primitives::tokens::type_size::caption()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_tertiary)
        .child(crate::i18n::shared(text.into()))
}

pub const TOOLTIP_PAD_X: f32 = 6.5;
pub const TOOLTIP_PAD_Y: f32 = 5.;
pub const TOOLTIP_RING: f32 = 0.5;
pub fn tooltip_text() -> f32 {
    crate::primitives::tokens::type_size::small()
}
pub const TOOLTIP_SHADOW_Y: f32 = 1.;
pub const TOOLTIP_SHADOW_RADIUS: f32 = 4.;

pub fn tooltip_above_plate_raw(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    let radius = ardia_theme::tokens::radius::control();
    div()
        .p(px(TOOLTIP_RING))
        .rounded(px(radius + TOOLTIP_RING))
        .border(px(TOOLTIP_RING))
        .border_color(p.tooltip_ring)
        .shadow(vec![shadow(
            p.tooltip_shadow,
            TOOLTIP_SHADOW_Y,
            TOOLTIP_SHADOW_RADIUS,
        )])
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

pub const CARD_SHADOW_Y: f32 = 6.;
pub const CARD_SHADOW_RADIUS: f32 = 16.;

pub fn hover_card(width: f32, p: &Palette) -> gpui::Div {
    hover_card_surface(p).w(px(width))
}

pub fn hover_card_surface(p: &Palette) -> gpui::Div {
    div()
        .rounded(px(ardia_theme::tokens::radius::panel()))
        .bg(p.panel)
        .border(px(0.5))
        .border_color(p.panel_border)
        .shadow(vec![shadow(
            p.card_shadow,
            CARD_SHADOW_Y,
            CARD_SHADOW_RADIUS,
        )])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate_size(
        cx: &mut gpui::VisualTestContext,
        text: &'static str,
        look: TooltipLook,
    ) -> gpui::Size<gpui::Pixels> {
        let measured = std::rc::Rc::new(Cell::new(gpui::Size::default()));
        let probe = std::rc::Rc::clone(&measured);
        let view = TooltipView {
            text: text.into(),
            detail: None,
            fill: gpui::black(),
            color: gpui::white(),
            detail_color: gpui::white(),
            shadows: tooltip_card_shadows(false),
            look,
            glass: false,
            glass_tint: gpui::transparent_black(),
            reveal_at: Instant::now(),
            shown_at: None,
            warm: false,
            waiting: false,
            was_shown: false,
        };
        cx.draw(
            gpui::point(gpui::px(0.), gpui::px(0.)),
            gpui::AvailableSpace::min_size(),
            move |_, _| {
                let plate = if look.is_native() {
                    native_tooltip_plate(&view, true)
                } else {
                    card_tooltip_plate(&view, true, 1.)
                };
                div().relative().child(plate).child(
                    gpui::canvas(move |bounds, _, _| probe.set(bounds.size), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
            },
        );
        measured.get()
    }

    const LONG_TIP: &str = "Open the link in a small window that floats above this one, then come back to this page when you are done reading it";

    #[gpui::test]
    fn a_long_card_tooltip_wraps_at_its_max_width_and_a_short_one_hugs_its_text(
        cx: &mut gpui::TestAppContext,
    ) {
        let cx = cx.add_empty_window();
        let look = card_look();
        let max = look.max_width.unwrap_or_default();
        let short = plate_size(cx, "Back", look);
        let long = plate_size(cx, LONG_TIP, look);
        assert!(f32::from(short.width) < max, "{short:?}");
        assert!(
            f32::from(long.width) <= max + 0.5,
            "the long tip stops at {max}: {long:?}"
        );
        assert!(
            f32::from(long.height) > f32::from(short.height) + look.text,
            "the long tip wraps onto more lines: {long:?} vs {short:?}"
        );
    }

    const WORN_TOOLTIP: &str = r#"{"metrics": {"tooltip": {"delay": 0.25, "fade": 0.12, "text": 12, "maxWidth": 296, "radius": 10, "padding": 10}}}"#;

    fn tooltip_built_after(
        cx: &mut gpui::TestAppContext,
        theme: Option<&str>,
        dwell: Duration,
    ) -> (bool, Duration) {
        let look = theme.map(|text| {
            let parsed = ardia_theme::theme_file::parse_theme_file("t.json", text);
            assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
            parsed.look
        });
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(look.flatten()),
        );
        let browser = crate::tests::support::Browser::open(cx);
        let target = ["toolbar-sidebar", "arc-sidebar-toggle"]
            .into_iter()
            .find_map(|selector| browser.bounds(cx, selector))
            .expect("the window shows a sidebar toggle button");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(target.center(), None, gpui::Modifiers::none());
        visual.run_until_parked();
        visual.executor().advance_clock(dwell);
        visual.run_until_parked();
        let built = browser.bounds(cx, TOOLTIP_PLATE).is_some();
        let delay = gpui::default_tooltip_show_delay();
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        (built, delay)
    }

    fn tab_row_tooltip_after_rest(cx: &mut gpui::TestAppContext, layout: &str) -> (bool, bool) {
        let text =
            format!(r#"{{"metrics": {{"tooltip": {{"delay": 0.25}}}}, "layout": {layout}}}"#);
        let parsed = ardia_theme::theme_file::parse_theme_file("t.json", &text);
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(parsed.look),
        );
        let browser = crate::tests::support::Browser::open(cx);
        browser.act(
            cx,
            ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("showTabHoverMenu", false),
                from_sync: false,
            },
        );
        let tab = browser.active();
        let selector: &'static str =
            Box::leak(format!("tab-row:{}", tab.as_str()).into_boxed_str());
        let row = browser.bounds(cx, selector).expect("the tab's row");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        for nudge in [0., 1.] {
            visual.simulate_mouse_move(
                row.center() + gpui::point(gpui::px(nudge), gpui::px(0.)),
                None,
                gpui::Modifiers::none(),
            );
            visual.run_until_parked();
        }
        visual.executor().advance_clock(Duration::from_millis(400));
        visual.run_until_parked();
        let plate = browser.bounds(cx, TOOLTIP_PLATE).is_some();
        let detail = browser.bounds(cx, TOOLTIP_DETAIL).is_some();
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        (plate, detail)
    }

    #[gpui::test]
    fn a_wrapping_rename_tooltip_paints_its_card_under_all_of_its_padding(
        cx: &mut gpui::TestAppContext,
    ) {
        let text = r#"{"metrics": {"tooltip": {"delay": 0.25, "maxWidth": 500, "padding": 10, "paddingY": 6.5, "text": 12, "radius": 14, "pointerRadius": 3}}, "layout": {"tabTooltip": "rename"}}"#;
        let parsed = ardia_theme::theme_file::parse_theme_file("t.json", text);
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(parsed.look),
        );
        let browser = crate::tests::support::Browser::open(cx);
        browser.act(
            cx,
            ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("showTabHoverMenu", false),
                from_sync: false,
            },
        );
        let tab = browser.active();
        browser.act(
            cx,
            ardia_state::Action::RenameTab {
                tab: tab.clone(),
                title: Some(
                    "Mac browser and agent benchmarks, Ardia against every other browser we could find, with every chart and table from the latest run"
                        .to_owned(),
                ),
            },
        );
        let selector: &'static str =
            Box::leak(format!("tab-row:{}", tab.as_str()).into_boxed_str());
        let row = browser.bounds(cx, selector).expect("the tab's row");
        let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        for nudge in [0., 1.] {
            visual.simulate_mouse_move(
                row.center() + gpui::point(gpui::px(nudge), gpui::px(0.)),
                None,
                gpui::Modifiers::none(),
            );
            visual.run_until_parked();
        }
        visual.executor().advance_clock(Duration::from_millis(400));
        visual.run_until_parked();
        let plate = browser.bounds(cx, TOOLTIP_PLATE).expect("the tooltip");
        let detail = browser.bounds(cx, TOOLTIP_DETAIL).expect("the hint line");
        let surface = browser.bounds(cx, TOOLTIP_SURFACE).expect("the card");
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(surface, plate);
        let left = f32::from(detail.left() - plate.left());
        assert!((left - 10.0).abs() < 0.5, "left inset {left}");
        let below = f32::from(plate.bottom() - detail.bottom());
        assert!((below - 6.5).abs() < 0.5, "bottom inset {below}");
        assert!(f32::from(plate.size.width) <= 500.5, "{plate:?}");
        assert!(f32::from(plate.size.width) > 400.0, "{plate:?}");
    }

    #[test]
    fn only_the_corner_nearest_the_pointer_takes_the_pointer_radius() {
        let bounds = gpui::Bounds::new(
            gpui::point(gpui::px(100.), gpui::px(100.)),
            gpui::size(gpui::px(200.), gpui::px(40.)),
        );
        let at = |x: f32, y: f32| {
            pointer_corners(bounds, gpui::point(gpui::px(x), gpui::px(y)), 14., 3.)
        };
        let below_right = at(99., 99.);
        assert_eq!(below_right.top_left, gpui::px(3.));
        assert_eq!(
            (
                below_right.top_right,
                below_right.bottom_left,
                below_right.bottom_right
            ),
            (gpui::px(14.), gpui::px(14.), gpui::px(14.))
        );
        assert_eq!(at(301., 99.).top_right, gpui::px(3.));
        assert_eq!(at(99., 141.).bottom_left, gpui::px(3.));
        assert_eq!(at(301., 141.).bottom_right, gpui::px(3.));
        assert_eq!(at(301., 141.).top_left, gpui::px(14.));
    }

    #[test]
    fn a_theme_without_a_pointer_radius_keeps_every_corner_alike() {
        let look = TooltipLook::from_metrics(|metric| match metric {
            Metric::TooltipRadius => Some(9.),
            _ => None,
        });
        assert_eq!(look.pointer_radius, 9.);
        assert_eq!(look.padding_y, None);
    }

    #[gpui::test]
    fn a_tab_row_tooltip_shows_the_rename_hint_only_when_the_theme_asks(
        cx: &mut gpui::TestAppContext,
    ) {
        assert_eq!(
            tab_row_tooltip_after_rest(cx, r#"{"tabTooltip": "rename"}"#),
            (true, true)
        );
    }

    #[gpui::test]
    fn a_tab_row_tooltip_keeps_one_text_without_the_rename_key(cx: &mut gpui::TestAppContext) {
        assert_eq!(tab_row_tooltip_after_rest(cx, "{}"), (true, false));
    }

    #[gpui::test]
    fn a_sidebar_tooltip_waits_for_the_worn_theme_delay(cx: &mut gpui::TestAppContext) {
        let (built, delay) =
            tooltip_built_after(cx, Some(WORN_TOOLTIP), Duration::from_millis(300));
        assert_eq!(delay, Duration::from_millis(250));
        assert!(
            built,
            "the sidebar toggle's tooltip shows after the theme's 0.25 s"
        );
    }

    #[gpui::test]
    fn without_a_theme_a_sidebar_tooltip_still_waits_half_a_second(cx: &mut gpui::TestAppContext) {
        let (early, delay) = tooltip_built_after(cx, None, Duration::from_millis(300));
        assert_eq!(delay, GPUI_TOOLTIP_DELAY);
        assert!(!early, "no tooltip before GPUI's 500 ms");
    }

    #[gpui::test]
    fn without_a_theme_a_sidebar_tooltip_shows_after_half_a_second(cx: &mut gpui::TestAppContext) {
        let (built, _) = tooltip_built_after(cx, None, Duration::from_millis(600));
        assert!(built, "the tooltip is built once GPUI's 500 ms pass");
    }

    #[gpui::test]
    fn a_fading_tooltip_paints_the_one_shadow_list_it_was_built_with(
        cx: &mut gpui::TestAppContext,
    ) {
        let view = TooltipView {
            text: "Back".into(),
            detail: None,
            fill: gpui::black(),
            color: gpui::white(),
            detail_color: gpui::white(),
            shadows: tooltip_card_shadows(false),
            look: card_look(),
            glass: false,
            glass_tint: gpui::transparent_black(),
            reveal_at: Instant::now(),
            shown_at: None,
            warm: false,
            waiting: false,
            was_shown: false,
        };
        let list = std::rc::Rc::as_ptr(&view.shadows);
        let cx = cx.add_empty_window();
        for frame in 0..4 {
            let opacity = frame as f32 / 4.;
            let plate = card_tooltip_plate(&view, true, opacity);
            assert_eq!(
                std::rc::Rc::strong_count(&view.shadows),
                2,
                "frame {frame} shares the tooltip's list instead of building one"
            );
            cx.draw(
                gpui::point(gpui::px(0.), gpui::px(0.)),
                gpui::AvailableSpace::min_size(),
                move |_, _| plate,
            );
            assert_eq!(std::rc::Rc::strong_count(&view.shadows), 1);
        }
        assert_eq!(std::rc::Rc::as_ptr(&view.shadows), list);
    }

    #[gpui::test]
    fn an_unthemed_tooltip_stays_on_one_line(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        let short = plate_size(cx, "Back", TooltipLook::NATIVE);
        let long = plate_size(cx, LONG_TIP, TooltipLook::NATIVE);
        assert_eq!(long.height, short.height);
        assert_eq!(
            f32::from(short.height),
            NATIVE_TOOLTIP_DROP - GPUI_TOOLTIP_NUDGE + NATIVE_TOOLTIP_HEIGHT
        );
        assert!(f32::from(long.width) > 296., "{long:?}");
    }

    #[test]
    fn tooltips_wait_like_macos_and_warm_up_after_one_was_shown() {
        let now = Instant::now();
        assert_eq!(tooltip_reveal_after(None, now), Duration::from_millis(1030));
        assert_eq!(
            tooltip_reveal_after(Some(now - Duration::from_millis(1200)), now),
            Duration::from_millis(1030)
        );
        assert_eq!(
            tooltip_reveal_after(Some(now - Duration::from_millis(600)), now),
            Duration::ZERO
        );
        assert_eq!(
            tooltip_reveal_after(Some(now - Duration::from_millis(16)), now),
            Duration::ZERO
        );
    }

    #[test]
    fn tooltip_drop_stamps_warm_window_only_when_previously_shown() {
        ACTIVE_TOOLTIPS.with(|active| active.set(0));
        LAST_TOOLTIP_SHOWN.with(|last| last.set(None));
        {
            let _unshown = TooltipView {
                text: "One".into(),
                detail: None,
                fill: gpui::black(),
                color: gpui::white(),
                detail_color: gpui::white(),
                shadows: tooltip_card_shadows(false),
                look: TooltipLook::NATIVE,
                glass: false,
                glass_tint: gpui::transparent_black(),
                reveal_at: Instant::now() + Duration::from_secs(1),
                shown_at: None,
                warm: false,
                waiting: false,
                was_shown: false,
            };
        }
        assert!(LAST_TOOLTIP_SHOWN.with(Cell::get).is_none());
        {
            let _shown = TooltipView {
                text: "Two".into(),
                detail: None,
                fill: gpui::black(),
                color: gpui::white(),
                detail_color: gpui::white(),
                shadows: tooltip_card_shadows(false),
                look: TooltipLook::NATIVE,
                glass: false,
                glass_tint: gpui::transparent_black(),
                reveal_at: Instant::now(),
                shown_at: None,
                warm: false,
                waiting: false,
                was_shown: true,
            };
        }
        assert!(LAST_TOOLTIP_SHOWN.with(Cell::get).is_some());
        LAST_TOOLTIP_SHOWN.with(|last| last.set(None));
        ACTIVE_TOOLTIPS.with(|active| active.set(0));
    }

    #[test]
    fn active_tooltip_keeps_next_tooltip_warm_without_a_heartbeat_timer() {
        ACTIVE_TOOLTIPS.with(|active| active.set(1));
        LAST_TOOLTIP_SHOWN
            .with(|last| last.set(Some(motion_clock::now() - Duration::from_secs(10))));
        let next = TooltipView::new("Next".into(), true);
        let cold_wait = tooltip_reveal_after(None, motion_clock::now());
        assert!(
            next.reveal_at
                .saturating_duration_since(motion_clock::now())
                < cold_wait
        );
        drop(next);
        ACTIVE_TOOLTIPS.with(|active| active.set(0));
        LAST_TOOLTIP_SHOWN.with(|last| last.set(None));
    }

    #[test]
    fn an_unthemed_tooltip_is_the_native_mimic() {
        assert!(TooltipLook::from_metrics(|_| None).is_native());
        assert_eq!(TooltipLook::NATIVE.show_delay(), GPUI_TOOLTIP_DELAY);
        assert_eq!(TooltipLook::NATIVE.opacity(Duration::ZERO, false), 1.);
    }

    fn card_look() -> TooltipLook {
        TooltipLook::from_metrics(|metric| {
            Some(match metric {
                Metric::TooltipDelay => 0.25,
                Metric::TooltipFade => 0.12,
                Metric::TooltipText => 12.,
                Metric::TooltipMaxWidth => 296.,
                Metric::TooltipRadius => 10.,
                Metric::TooltipPadding => 10.,
                _ => return None,
            })
        })
    }

    #[test]
    fn the_tooltip_reads_the_worn_theme_and_nothing_else() {
        let parsed = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r#"{"metrics": {"tooltip": {"delay": 0.25, "fade": 0.12, "text": 12, "maxWidth": 296, "radius": 10, "padding": 10}}}"#,
        );
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        ardia_theme::theme_look::set_thread_look(
            ardia_theme::theme_look::ThreadLook::from_override(parsed.look),
        );
        let worn = TooltipLook::current();
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let bare = TooltipLook::current();
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(worn, card_look());
        assert!(bare.is_native());
    }

    #[test]
    fn a_themed_tooltip_shows_after_its_own_delay() {
        let look = card_look();
        let now = Instant::now();
        assert_eq!(look.show_delay(), Duration::from_millis(250));
        assert_eq!(tooltip_reveal_after_for(&look, None, now), Duration::ZERO);
        let slow = TooltipLook {
            delay: Some(Duration::from_millis(800)),
            ..look
        };
        assert_eq!(slow.show_delay(), GPUI_TOOLTIP_DELAY);
        assert_eq!(
            tooltip_reveal_after_for(&slow, None, now),
            Duration::from_millis(300)
        );
        assert_eq!(
            tooltip_reveal_after_for(&slow, Some(now), now),
            Duration::ZERO
        );
    }

    #[test]
    fn a_themed_tooltip_fades_in_and_reduce_motion_jumps() {
        let look = card_look();
        assert_eq!(look.opacity(Duration::ZERO, false), 0.);
        let half = look.opacity(Duration::from_millis(60), false);
        assert!(half > 0.5 && half < 1., "{half}");
        assert_eq!(look.opacity(Duration::from_millis(120), false), 1.);
        assert_eq!(look.opacity(Duration::ZERO, true), 1.);
    }

    #[test]
    fn a_tooltip_shown_right_after_another_is_warm_and_skips_its_fade() {
        let now = Instant::now();
        assert!(!tooltip_is_warm(None, now));
        assert!(tooltip_is_warm(Some(now), now + Duration::from_millis(100)));
        assert!(!tooltip_is_warm(
            Some(now),
            now + TOOLTIP_WARM_WINDOW + Duration::from_millis(1)
        ));
    }

    #[test]
    fn negative_or_broken_tooltip_times_fall_back() {
        let look = TooltipLook::from_metrics(|metric| match metric {
            Metric::TooltipDelay => Some(f32::NAN),
            Metric::TooltipFade => Some(-1.),
            _ => None,
        });
        assert!(look.is_native());
    }

    #[test]
    fn unthemed_overlay_roles_are_all_unset() {
        let _base = ardia_theme::theme_file::base_theme_here(None);
        assert_eq!(overlay_roles(false), OverlayRoles::default());
        assert_eq!(overlay_roles(true), OverlayRoles::default());
        assert_eq!(tooltip_colors(true), native_tooltip_colors(true));
        assert_eq!(
            tooltip_card_shadow(false),
            gpui::black().opacity(TOOLTIP_CARD_SHADOW)
        );
    }

    #[test]
    fn tooltip_plates_use_the_measured_system_colours() {
        let (dark_fill, dark_text) = native_tooltip_colors(true);
        let (light_fill, light_text) = native_tooltip_colors(false);
        assert!(dark_fill.l < 0.3 && dark_text.l > 0.9);
        assert!(light_fill.l > 0.9 && light_text.l < 0.3);
    }
}
