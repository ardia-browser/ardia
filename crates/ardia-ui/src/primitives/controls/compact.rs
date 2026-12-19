use crate::look::Palette;
use crate::primitives::a11y::Accessible;
use crate::scale::px;
use ardia_theme::tokens::{DISABLED_OPACITY, TypeSize, icon_button, radius, space};
use gpui::{App, ClickEvent, Div, Stateful, Window, div, prelude::*};

const CARD_SELECTED_TINT: f32 = 0x26 as f32 / 255.0;

pub(crate) fn inline_action(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    ink: gpui::Hsla,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    super::PushButton::surface(id, label, press)
        .flex()
        .items_center()
        .gap(px(ardia_theme::tokens::space::XS))
        .text_size(px(TypeSize::Body.points()))
        .text_color(ink)
        .cursor_pointer()
        .hover(|s| s.underline())
}

pub(crate) fn action_chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    height: f32,
    corner: f32,
    primary: bool,
    p: &Palette,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (hover, pressed) = (p.toolbar_hover, p.toolbar_pressed);
    div()
        .id(id)
        .a11y_button(label)
        .on_click(press)
        .h(px(height))
        .px(px(ardia_theme::tokens::space::M))
        .rounded(px(corner))
        .bg(if primary { p.text } else { p.url_pill })
        .text_color(if primary { p.on_go } else { p.text })
        .when(primary, |d| {
            d.hover(|s| s.opacity(0.85)).active(|s| s.opacity(0.85))
        })
        .when(!primary, |d| {
            d.hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed))
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(ardia_theme::tokens::space::XS))
        .text_size(px(TypeSize::Small.points()))
        .line_height(px(TypeSize::Small.line_height()))
        .font_weight(gpui::FontWeight::MEDIUM)
}

pub(crate) fn compact_action(
    id: &'static str,
    title: &'static str,
    label: &'static str,
    padding: f32,
    enabled: bool,
    p: &Palette,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover = p.toolbar_hover;
    let pressed = p.toolbar_pressed;
    div()
        .id(id)
        .a11y_button(label)
        .aria_disabled(!enabled)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .min_w(px(icon_button::L.box_size))
        .h(px(icon_button::M.box_size))
        .px(px(padding))
        .rounded(px(radius::badge()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(TypeSize::Body.points()))
        .text_color(p.text)
        .when(!enabled, |this| this.opacity(DISABLED_OPACITY))
        .when(enabled, |this| {
            this.hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .on_click(press)
        })
        .child(crate::i18n::t(title))
}

pub(crate) fn media_action(
    id: &'static str,
    label: &'static str,
    height: f32,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use crate::primitives::theme_bridge::hsla;
    use ardia_theme::tokens::{media, space};
    let fill = hsla(media::HUD_CONTROL);
    super::PushButton::surface(id, label, press)
        .h(px(height))
        .px(px(space::ML))
        .flex()
        .items_center()
        .gap(px(space::XS))
        .rounded_full()
        .bg(fill)
        .text_color(hsla(media::FOREGROUND))
        .cursor_pointer()
        .hover(move |s| s.bg(hsla(media::FOREGROUND).opacity(0.24)))
        .active(move |s| s.bg(hsla(media::FOREGROUND).opacity(0.3)))
}

impl crate::primitives::list::ListRow {
    pub fn option(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        fill: gpui::Hsla,
        hover: gpui::Hsla,
    ) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        Self::option_surface(id, label.clone(), selected, fill, hover).child(label)
    }

    pub fn compact_option(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        fill: gpui::Hsla,
        hover: gpui::Hsla,
        ink: gpui::Hsla,
    ) -> Stateful<Div> {
        Self::option(id, label, selected, fill, hover)
            .px(px(space::M))
            .text_color(ink)
    }

    pub fn compact_tab(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let label = label.into();
        let ink = if selected { p.text } else { p.text_secondary };
        let weight = if selected {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        };
        Self::option_surface(id, label.clone(), selected, p.row_selected, p.row_hover)
            .child(crate::primitives::steady_weight::steady_weight_label(
                label,
                weight,
                gpui::FontWeight::SEMIBOLD,
            ))
            .px(px(space::M))
            .text_color(ink)
            .py(px(space::XS))
            .rounded(px(ardia_theme::tokens::concentric(
                radius::control(),
                space::XXS,
            )))
            .text_size(px(TypeSize::Small.points()))
            .cursor_pointer()
    }

    pub(crate) fn option_surface(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        fill: gpui::Hsla,
        hover: gpui::Hsla,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .a11y_raw(crate::primitives::a11y::Role::ListBoxOption, label)
            .aria_selected(selected)
            .flex()
            .items_center()
            .when(selected, |row| row.bg(fill))
            .hover(move |style| style.bg(hover))
    }
}

impl crate::primitives::sheets::Dialog {
    pub fn layer(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
    }
}

impl super::PushButton {
    pub(crate) fn swatch(
        id: gpui::SharedString,
        label: impl Into<gpui::SharedString>,
        fill: gpui::Hsla,
        selected: bool,
        size: f32,
    ) -> Stateful<Div> {
        Self::choice(id.clone(), label, selected)
            .group(id)
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(selected, |this| {
                this.border(px(ardia_theme::tokens::swatch::RING))
                    .border_color(fill)
            })
    }

    pub(crate) fn choice(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .a11y(crate::primitives::a11y::Role::RadioButton, label)
            .a11y_toggled(selected)
            .cursor_pointer()
    }

    pub(crate) fn card(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let hover = p.row_hover;
        Self::card_face(Self::choice(id, label, selected), selected, p)
            .when(!selected, |this| this.hover(move |style| style.bg(hover)))
    }

    pub(crate) fn card_face<E: Styled + ParentElement>(face: E, selected: bool, p: &Palette) -> E {
        Self::choice_ring(face, selected, p).bg(Self::card_fill(selected, p))
    }

    pub(crate) fn card_fill(selected: bool, p: &Palette) -> gpui::Hsla {
        if selected {
            p.form_accent.opacity(CARD_SELECTED_TINT)
        } else {
            p.group_box
        }
    }

    pub(crate) fn choice_ring<E: Styled + ParentElement>(
        face: E,
        selected: bool,
        p: &Palette,
    ) -> E {
        let edge = if selected {
            p.form_accent
        } else {
            p.group_stroke
        };
        super::selection_frame(face, selected, radius::card(), edge)
    }

    pub(crate) fn link(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
        div()
            .id(id)
            .a11y_raw(crate::primitives::a11y::Role::Link, label.clone())
            .cursor_pointer()
            .on_click(press)
            .child(label)
    }

    pub(crate) fn subtle_link(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        p: &Palette,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        Self::link(id, label, press)
            .text_size(px(TypeSize::Small.points()))
            .line_height(px(TypeSize::Small.line_height()))
            .text_color(p.text_tertiary)
    }

    pub(crate) fn field_target(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        p: &Palette,
    ) -> Stateful<Div> {
        let hover = p.toolbar_hover;
        Self::target(id, label)
            .rounded(px(radius::field()))
            .hover(move |style| style.bg(hover))
    }

    pub(crate) fn press_target(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        press: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .a11y_button(label)
            .on_mouse_down(gpui::MouseButton::Left, press)
    }
}

impl super::Checkbox {
    pub(crate) fn row(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        checked: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .a11y(crate::primitives::a11y::Role::CheckBox, label)
            .a11y_toggled(checked)
            .flex()
            .cursor_pointer()
    }
}

impl super::TabControl {
    pub(crate) fn pill(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        selected: bool,
        height: f32,
        hoverable: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let hover = p.row_hover;
        div()
            .id(id)
            .a11y_raw(crate::primitives::a11y::Role::Tab, label)
            .aria_selected(selected)
            .relative()
            .flex_none()
            .h(px(height))
            .rounded(px(ardia_theme::tokens::capsule(height)))
            .when(hoverable && !selected, |this| {
                this.hover(move |style| style.bg(hover))
            })
    }
}

impl super::PushButton {
    pub(crate) fn caption_link(
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        p: &Palette,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        Self::surface(id, label, press)
            .cursor_pointer()
            .text_size(px(TypeSize::Caption.points()))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(p.accent)
            .hover(|s| s.underline())
            .child(crate::i18n::t(label))
    }
    pub(crate) fn outlined_caption(
        id: gpui::SharedString,
        label: &'static str,
        ink: gpui::Hsla,
        p: &Palette,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let fill = p.divider;
        Self::surface(id.clone(), label, press)
            .debug_selector(move || id.to_string())
            .px(px(ardia_theme::tokens::space::M))
            .py(px(3.))
            .rounded(px(ardia_theme::tokens::concentric(radius::control(), 3.)))
            .border_1()
            .border_color(fill)
            .text_color(ink)
            .text_size(px(TypeSize::Caption.points()))
            .cursor_pointer()
            .hover(move |s| s.bg(fill))
            .child(crate::i18n::t(label))
    }
}
impl super::Slider {
    pub(crate) fn custom_track(
        id: gpui::SharedString,
        label: &'static str,
        value: String,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .a11y(crate::primitives::a11y::Role::Slider, label)
            .aria_value(value)
            .relative()
            .cursor_pointer()
    }
    pub(crate) fn revealed_track(
        id: gpui::SharedString,
        label: &'static str,
        value: String,
        reveal: f32,
    ) -> Stateful<Div> {
        Self::custom_track(id, label, value).opacity(reveal)
    }
    pub(crate) fn dial(
        id: gpui::SharedString,
        label: &'static str,
        value: String,
        side: f32,
        p: &Palette,
    ) -> Stateful<Div> {
        Self::custom_track(id, label, value)
            .flex_none()
            .size(px(side))
            .rounded_full()
            .bg(p.control)
            .border_1()
            .border_color(p.control_border)
    }
}
impl super::MenuRow {
    pub(crate) fn panel_option(
        id: impl Into<gpui::ElementId>,
        label: gpui::SharedString,
        pressable: bool,
        selected: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        Self::panel(id, label.clone(), pressable, p)
            .a11y(crate::primitives::a11y::Role::ListBoxOption, label)
            .aria_selected(selected)
            .when(selected, |this| this.bg(p.menu_hover))
    }

    pub(crate) fn panel_with_detail(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        pressable: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        Self::panel(id, label, pressable, p).py(px(space::XS))
    }

    pub(crate) fn panel(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        pressable: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        use ardia_theme::layout::panel;
        let row = if pressable {
            Self::interactive(id, label, false, false, p)
                .role(crate::primitives::a11y::Role::Button)
        } else {
            crate::primitives::list::ListRow::base(id, panel::row_radius())
        };
        row.flex_none()
            .px(px(panel::ROW_PADDING))
            .gap(px(panel::ICON_GAP))
    }

    pub(crate) fn droppable(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        highlighted: bool,
        drop_ring: bool,
        disabled: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let ring = p.accent;
        Self::interactive(id, label, highlighted || drop_ring, disabled, p)
            .px(px(ardia_theme::layout::panel::ROW_PADDING))
            .when(drop_ring, |row| {
                row.border(px(crate::primitives::tokens::border::DROP))
                    .border_color(ring)
            })
    }

    pub(crate) fn interactive(
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        highlighted: bool,
        disabled: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let (hover, pressed) = (p.menu_hover, p.popover_row_pressed);
        div()
            .id(id)
            .a11y(crate::primitives::a11y::Role::MenuItem, label)
            .rounded(px(ardia_theme::layout::panel::row_radius()))
            .flex()
            .items_center()
            .when(disabled, |row| row.aria_disabled(true).opacity(0.4))
            .when(!disabled, |row| {
                row.cursor_pointer()
                    .when(highlighted, |row| row.bg(hover))
                    .when(!highlighted, |row| {
                        row.hover(move |s| s.bg(hover))
                            .active(move |s| s.bg(pressed))
                    })
            })
    }
}
