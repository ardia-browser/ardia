use gpui::{
    AnyElement, Bounds, Context, DragMoveEvent, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Styled, canvas, div, img, prelude::*,
};
use state::boosts::{BoostAppearance, BoostColors};
use theme::profile_theme::{PAD_LIGHTNESS, pad_color};

use crate::boosts::bind;
use crate::boosts::editor::BoostEditorView;
use crate::boosts::tokens;
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::look::Palette;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, EmptyDrag, PushButton, Segmented, Slider};
use crate::primitives::theme_bridge::hsla;
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use crate::theme_editor::pad_image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Primary,
    Edge,
}

#[derive(Clone, Copy)]
struct WheelDrag;

const EDGE_REACH: f32 = 4.0;
const APPEARANCES: [Option<BoostAppearance>; 3] = [
    None,
    Some(BoostAppearance::Light),
    Some(BoostAppearance::Dark),
];

fn wrap360(degrees: f64) -> f64 {
    degrees.rem_euclid(360.0)
}

fn wrap180(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

fn around(degrees: f64, radius: f64) -> (f64, f64) {
    let rad = degrees.to_radians();
    (radius * rad.cos(), radius * rad.sin())
}

fn dot(degrees: f64, saturation: f64, size: f32) -> AnyElement {
    let half = f64::from(tokens::WHEEL) / 2.0;
    let (x, y) = around(degrees, saturation * half);
    let colour = pad_color(
        (half + x) / f64::from(tokens::WHEEL),
        (half + y) / f64::from(tokens::WHEEL),
        PAD_LIGHTNESS,
    );
    div()
        .absolute()
        .left(px((half + x) as f32 - size / 2.0))
        .top(px((half + y) as f32 - size / 2.0))
        .size(px(size))
        .rounded_full()
        .border(px(3.0))
        .border_color(gpui::white())
        .bg(hsla(colour.to_rgba()))
        .into_any_element()
}

fn unit(bounds: Bounds<Pixels>, position: Point<Pixels>) -> (f64, f64) {
    let half_width = f64::from(f32::from(bounds.size.width)) / 2.0;
    let half_height = f64::from(f32::from(bounds.size.height)) / 2.0;
    if half_width <= 0.0 || half_height <= 0.0 {
        return (0.0, 0.0);
    }
    (
        (f64::from(f32::from(position.x - bounds.center().x))) / half_width,
        (f64::from(f32::from(position.y - bounds.center().y))) / half_height,
    )
}

impl BoostEditorView {
    fn shown_colors(&self) -> Option<BoostColors> {
        self.draft_colors
            .unwrap_or_else(|| self.stored().and_then(|boost| boost.colors))
    }

    fn wheel_down(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, y) = unit(self.wheel.get(), position);
        let reach = f64::from((tokens::EDGE_DOT / 2.0 + EDGE_REACH) / (tokens::WHEEL / 2.0));
        let on_edge = self.shown_colors().is_some_and(|colors| {
            let (edge_x, edge_y) = around(colors.hue + colors.offset, 1.0);
            (edge_x - x).hypot(edge_y - y) <= reach
        });
        self.grab
            .set(if on_edge { Grab::Edge } else { Grab::Primary });
        if !on_edge {
            self.wheel_to(position, cx);
        }
    }

    fn wheel_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, y) = unit(self.wheel.get(), position);
        let degrees = wrap360(y.atan2(x).to_degrees());
        let shown = self.shown_colors();
        let base = shown.unwrap_or_default();
        let colors = match (self.grab.get(), shown) {
            (Grab::Edge, Some(_)) => BoostColors {
                offset: wrap180(degrees - base.hue).round(),
                ..base
            },
            _ => BoostColors {
                hue: degrees.round(),
                saturation: x.hypot(y).min(1.0),
                ..base
            },
        };
        self.set_colors(Some(colors), false, cx);
    }

    fn change_color(
        &mut self,
        settle: bool,
        edit: impl FnOnce(&mut BoostColors),
        cx: &mut Context<Self>,
    ) {
        let mut colors = self.shown_colors().unwrap_or_default();
        edit(&mut colors);
        self.set_colors(Some(colors), settle, cx);
    }

    fn wheel(&self, colors: Option<BoostColors>, cx: &mut Context<Self>) -> AnyElement {
        let recorded = self.wheel.clone();
        div()
            .id("boost-wheel")
            .debug_selector(|| "boost-wheel".into())
            .a11y(Role::Slider, "Colour wheel")
            .relative()
            .flex_none()
            .self_center()
            .size(px(tokens::WHEEL))
            .child(
                canvas(move |bounds, _, _| recorded.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                img(pad_image())
                    .absolute()
                    .inset_0()
                    .size(px(tokens::WHEEL)),
            )
            .children(colors.map(|colors| {
                div()
                    .absolute()
                    .inset_0()
                    .child(dot(colors.hue + colors.offset, 1.0, tokens::EDGE_DOT))
                    .child(dot(colors.hue, colors.saturation, tokens::DOT))
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.wheel_down(event.position, cx);
                }),
            )
            .on_drag(WheelDrag, |_, _, _, cx| cx.new(|_| EmptyDrag))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<WheelDrag>, _, cx| {
                    this.wheel_to(event.event.position, cx);
                }),
            )
            .into_any_element()
    }

    fn color_slider(
        &self,
        id: &'static str,
        label: &'static str,
        value: f64,
        p: &Palette,
        cx: &mut Context<Self>,
        apply: fn(&mut BoostColors, f64),
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(
                div()
                    .text_size(px(type_size::caption()))
                    .text_color(p.text_secondary)
                    .child(label),
            )
            .child(Slider::new(id, value as f32, p).on_change(bind(
                cx,
                move |this: &mut Self, value: f32, _, cx| {
                    this.change_color(false, |colors| apply(colors, f64::from(value)), cx)
                },
            )))
            .into_any_element()
    }

    fn invert_button(
        &self,
        colors: Option<BoostColors>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inverted = colors.is_some_and(|colors| colors.invert);
        let tooltip = if inverted {
            "Restore lightness"
        } else {
            "Invert lightness"
        };
        div()
            .id("boost-invert")
            .a11y_button(tooltip)
            .flex_none()
            .size(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::tokens::radius::control()))
            .cursor_pointer()
            .when(inverted, |this| this.bg(p.control_pressed))
            .hover(|style| style.bg(p.control_hover))
            .tooltip(crate::primitives::controls::tooltip(tooltip.into(), p))
            .child(symbol(
                self.host.as_ref(),
                if inverted {
                    "lightbulb.slash.fill"
                } else {
                    "lightbulb.fill"
                },
                13.0,
                16.0,
                SymbolWeight::Regular,
                if inverted { p.accent } else { p.icon },
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.change_color(true, |colors| colors.invert = !colors.invert, cx)
            }))
            .into_any_element()
    }

    fn advanced_sliders(
        &self,
        colors: BoostColors,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let scheme = APPEARANCES
            .iter()
            .position(|appearance| *appearance == colors.appearance)
            .unwrap_or(0);
        vec![
            self.color_slider(
                "boost-original-saturation",
                "Original Saturation",
                colors.original_saturation,
                p,
                cx,
                |colors, value| colors.original_saturation = value,
            ),
            self.color_slider(
                "boost-contrast",
                "Contrast",
                colors.contrast,
                p,
                cx,
                |colors, value| colors.contrast = value,
            ),
            self.color_slider(
                "boost-brightness",
                "Brightness",
                (colors.brightness + 1.0) / 2.0,
                p,
                cx,
                |colors, value| colors.brightness = value * 2.0 - 1.0,
            ),
            Segmented::new("boost-scheme", scheme, p)
                .option("Auto", None)
                .option("Light", None)
                .option("Dark", None)
                .fill(true)
                .on_select(bind(cx, |this: &mut Self, index: usize, _, cx| {
                    let appearance = APPEARANCES.get(index).copied().flatten();
                    this.change_color(true, |colors| colors.appearance = appearance, cx)
                }))
                .into_any_element(),
        ]
    }

    pub(super) fn colors_section(
        &self,
        colors: Option<BoostColors>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let advanced = self.advanced;
        div()
            .flex()
            .flex_col()
            .gap(px(space::L))
            .child(self.wheel(colors, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S))
                    .child(self.invert_button(colors, p, cx))
                    .child(div().flex_1())
                    .child(
                        PushButton::new("boost-colors-reset", "Reset", p)
                            .kind(ButtonKind::Link)
                            .disabled(colors.is_none())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_colors(None, true, cx)),
                            ),
                    )
                    .child(
                        PushButton::new(
                            "boost-colors-advanced",
                            if advanced {
                                "Hide Advanced"
                            } else {
                                "Advanced"
                            },
                            p,
                        )
                        .kind(ButtonKind::Link)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.advanced = !this.advanced;
                            cx.notify();
                        })),
                    ),
            )
            .when(advanced, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::M))
                        .children(self.advanced_sliders(colors.unwrap_or_default(), p, cx)),
                )
            })
            .into_any_element()
    }
}
