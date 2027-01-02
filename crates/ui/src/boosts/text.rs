use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*,
};
use state::boosts::{
    BOOST_FONTS, BOOST_SIZES, Boost, BoostCase, BoostPatch, google_fonts, is_google_family,
};

use crate::boosts::editor::BoostEditorView;
use crate::boosts::tokens;
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::look::Palette;
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::{search_field_box, tooltip};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

fn next<T: Copy + PartialEq>(list: &[T], current: T) -> T {
    let at = list.iter().position(|item| *item == current).unwrap_or(0);
    list[(at + 1) % list.len()]
}

pub fn case_label(case: BoostCase) -> &'static str {
    match case {
        BoostCase::None => "Case",
        BoostCase::Lower => "lower",
        BoostCase::Upper => "UPPER",
        BoostCase::Title => "Title",
    }
}

fn first_google_matches(query: &str) -> Vec<&'static str> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    google_fonts()
        .filter(|family| family.to_lowercase().contains(&needle))
        .take(tokens::GOOGLE_RESULTS)
        .collect()
}

impl BoostEditorView {
    fn set_font(&mut self, font: Option<String>, cx: &mut Context<Self>) {
        self.dispatch(BoostPatch {
            font: Some(font),
            ..BoostPatch::default()
        });
        cx.notify();
    }

    fn choose_google_font(&mut self, family: &str, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_text("", false, cx));
        self.set_font(Some(family.to_owned()), cx);
    }

    pub(super) fn pick_first_google_font(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_owned();
        if let Some(family) = first_google_matches(&query).first() {
            self.choose_google_font(family, cx);
        }
    }

    fn font_tile(
        &self,
        index: usize,
        family: &'static str,
        selected: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(("boost-font", index))
            .a11y_button(family)
            .flex_none()
            .size(px(tokens::FONT_TILE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::tokens::radius::tile()))
            .border(px(if selected { 1.5 } else { 0.5 }))
            .border_color(if selected { p.accent } else { p.group_border })
            .bg(p.group_fill)
            .cursor_pointer()
            .hover(|style| style.bg(p.control_hover))
            .active(|style| style.bg(p.control_pressed))
            .tooltip(tooltip(family.into(), p))
            .font_family(family)
            .text_size(px(type_size::title()))
            .child("Aa")
            .on_click(cx.listener(move |this, _, _, cx| {
                let font = (!selected).then(|| family.to_owned());
                this.set_font(font, cx);
            }))
            .into_any_element()
    }

    fn google_font_picker(
        &self,
        stored: &Boost,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let results = first_google_matches(self.search.read(cx).text());
        let google = stored
            .font
            .as_deref()
            .filter(|font| is_google_family(font))
            .map(str::to_owned);
        let row = |id: ElementId, title: SharedString, selected: bool| {
            div()
                .id(id)
                .h(px(28.0))
                .px(px(space::M))
                .flex()
                .items_center()
                .rounded(px(theme::tokens::radius::control()))
                .text_size(px(type_size::body()))
                .cursor_pointer()
                .when(selected, |this| this.bg(p.row_selected))
                .hover(|style| style.bg(p.row_hover))
                .child(title)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(
                search_field_box(p)
                    .debug_selector(|| "boost-google-search".into())
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .children(results.iter().enumerate().map(|(index, family)| {
                let family = *family;
                row(
                    ElementId::Name(format!("boost-google-{index}").into()),
                    family.into(),
                    stored.font.as_deref() == Some(family),
                )
                .a11y_button(family)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_google_font(family, cx)))
            }))
            .when_some(google.filter(|_| results.is_empty()), |this, family| {
                this.child(
                    row(
                        ElementId::Name("boost-google-chosen".into()),
                        format!("{family} · Google font").into(),
                        true,
                    )
                    .tooltip(tooltip("Remove font".into(), p))
                    .on_click(cx.listener(|this, _, _, cx| this.set_font(None, cx))),
                )
            })
            .into_any_element()
    }

    fn tool_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        title: impl Into<SharedString>,
        label: &'static str,
        active: bool,
        p: &Palette,
    ) -> gpui::Stateful<gpui::Div> {
        let title: SharedString = title.into();
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .a11y_button(label)
            .flex_1()
            .h(px(tokens::TOOL_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(space::XS))
            .rounded(px(theme::tokens::radius::tile()))
            .border(px(0.5))
            .border_color(p.group_border)
            .bg(if active {
                p.control_pressed
            } else {
                p.group_fill
            })
            .text_size(px(type_size::small()))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { p.accent } else { p.text })
            .cursor_pointer()
            .hover(|style| style.bg(p.control_hover))
            .active(|style| style.bg(p.control_pressed))
            .tooltip(tooltip(label.into(), p))
            .child(symbol(
                self.host.as_ref(),
                glyph,
                12.0,
                16.0,
                SymbolWeight::Medium,
                if active { p.accent } else { p.icon },
            ))
            .child(title)
    }

    fn text_tools(&self, stored: &Boost, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let size = stored.size;
        let case = stored.text_case;
        let zap_label = if self.zapping {
            "Stop Zapping"
        } else {
            "Hide elements on the page"
        };
        div()
            .flex()
            .flex_row()
            .gap(px(space::S))
            .child(
                self.tool_button(
                    "boost-size",
                    "textformat.size",
                    format!("{size}%"),
                    "Change page zoom",
                    false,
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch(BoostPatch {
                        size: Some(next(&BOOST_SIZES, size)),
                        ..BoostPatch::default()
                    });
                    cx.notify();
                })),
            )
            .child(
                self.tool_button(
                    "boost-case",
                    "textformat",
                    case_label(case),
                    "Change text case",
                    false,
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch(BoostPatch {
                        text_case: Some(next(&BoostCase::ALL, case)),
                        ..BoostPatch::default()
                    });
                    cx.notify();
                })),
            )
            .child(
                self.tool_button("boost-zap", "bolt.fill", "Zap", zap_label, self.zapping, p)
                    .when(self.tab.is_none(), |this| this.opacity(0.4))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_zap(cx))),
            )
            .into_any_element()
    }

    pub(super) fn text_section(
        &self,
        stored: &Boost,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tiles = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(tokens::FONT_GAP))
            .children(BOOST_FONTS.iter().enumerate().map(|(index, family)| {
                self.font_tile(
                    index,
                    family,
                    stored.font.as_deref() == Some(*family),
                    p,
                    cx,
                )
            }));
        vec![
            div()
                .flex()
                .flex_col()
                .gap(px(space::M))
                .child(tiles)
                .child(self.google_font_picker(stored, p, cx))
                .into_any_element(),
            self.text_tools(stored, p, cx),
        ]
    }
}
