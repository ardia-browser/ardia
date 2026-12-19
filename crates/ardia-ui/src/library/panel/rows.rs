use super::*;
use crate::primitives::tokens::space;

pub fn empty_title(section: Section, searching: bool) -> &'static str {
    if searching {
        return "No Results";
    }
    match section {
        Section::Media => "No Media",
        Section::Downloads => "No Downloads",
        Section::Profiles => "No Profiles",
        Section::History => "No History",
    }
}

pub fn empty_state(c: &Chrome, title: &'static str, action: Option<AnyElement>) -> AnyElement {
    let p = c.p;
    div()
        .id("library-empty")
        .debug_selector(|| "library-empty".into())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::M))
        .pb(px(EMPTY_LIFT))
        .child(
            TextRole::TitleEmphasis
                .apply_keeping_leading(div())
                .id("library-empty-title")
                .a11y(Role::Label, title)
                .text_color(p.text_secondary)
                .child(title),
        )
        .children(action)
        .into_any_element()
}

pub fn day_header(c: &Chrome, title: &str) -> AnyElement {
    TextRole::CaptionStrong
        .apply_keeping_leading(div())
        .h(px(DAY_HEADER))
        .w_full()
        .flex()
        .items_end()
        .pb(px(HEADER_GAP))
        .px(px(ROW_PAD))
        .text_color(c.p.text_secondary)
        .truncate()
        .child(SharedString::from(title.to_owned()))
        .into_any_element()
}

pub fn row_shell(
    c: &Chrome,
    id: SharedString,
    label: SharedString,
    lit: bool,
) -> gpui::Stateful<gpui::Div> {
    let p = *c.p;
    div()
        .id(id)
        .a11y_button(label)
        .h(px(ROW))
        .w_full()
        .rounded(px(row_radius()))
        .flex()
        .items_center()
        .gap(px(ICON_GAP))
        .pl(px(ROW_PAD))
        .pr(px(ROW_PAD))
        .map(|this| row_fill(this, &p, lit))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemColors {
    pub rest: Option<gpui::Hsla>,
    pub hover: gpui::Hsla,
    pub outline: Option<gpui::Hsla>,
}

impl ItemColors {
    pub fn outline_width(&self) -> f32 {
        if self.outline.is_some() { 1.0 } else { 0.0 }
    }
}

fn themed_item(name: &str, dark: bool) -> Option<gpui::Hsla> {
    ardia_theme::theme_file::themed_color(name, dark).map(crate::primitives::theme_bridge::hsla)
}

pub fn item_colors(p: &crate::look::Palette) -> ItemColors {
    ItemColors {
        rest: themed_item("libraryItem", p.dark),
        hover: themed_item("libraryItemHover", p.dark).unwrap_or(p.tab_hover),
        outline: themed_item("libraryItemOutline", p.dark),
    }
}

pub fn row_fill(
    this: gpui::Stateful<gpui::Div>,
    p: &crate::look::Palette,
    lit: bool,
) -> gpui::Stateful<gpui::Div> {
    let (hover, pressed) = (p.tab_hover, p.tab_pressed);
    this.when(lit, |this| this.bg(hover))
        .when(!lit, |this| TabControl::hover_wash(this, hover))
        .map(|this| TabControl::press_wash(this, pressed))
}

pub fn two_lines(
    c: &Chrome,
    title: SharedString,
    subtitle: SharedString,
    subtitle_color: gpui::Hsla,
    faded: bool,
    extra: Option<AnyElement>,
) -> AnyElement {
    let p = c.p;
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            TextRole::Body
                .apply(div())
                .text_color(if faded { p.text_secondary } else { p.text })
                .truncate()
                .child(title),
        )
        .children(extra)
        .child(
            TextRole::Caption
                .apply(div())
                .text_color(subtitle_color)
                .truncate()
                .child(subtitle),
        )
        .into_any_element()
}

pub fn scrolled_list(
    c: &Chrome,
    section: Section,
    rows: AnyElement,
    handle: &gpui::ScrollHandle,
) -> AnyElement {
    div()
        .id(list_key(c.window.id.as_str(), section))
        .size_full()
        .overflow_y_scroll()
        .track_scroll(handle)
        .pb(px(PAD))
        .child(rows)
        .into_any_element()
}
