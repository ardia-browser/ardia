use std::sync::atomic::{AtomicBool, Ordering};

use ardia_state::boosts::Boost;
use gpui::{AnyElement, Context, Entity, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};

use crate::boosts::editor::BoostEditorView;
use crate::boosts::tokens;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::text_input::{TextInput, multiline_text_field};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

static JAVASCRIPT_ALLOWED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodePane {
    Css,
    Js,
}

pub fn code_field(input: &Entity<TextInput>, height: f32, p: &Palette) -> AnyElement {
    div()
        .font_family(tokens::CODE_FONT)
        .child(multiline_text_field(input, p, false).h(px(height)))
        .into_any_element()
}

impl BoostEditorView {
    fn pane_button(
        &self,
        id: &'static str,
        title: &'static str,
        pane: CodePane,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.code_pane == pane;
        div()
            .id(id)
            .cursor_pointer()
            .px(px(space::S))
            .rounded(px(ardia_theme::tokens::radius::control()))
            .text_size(px(type_size::small()))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active { p.text } else { p.text_secondary })
            .hover(|style| style.bg(p.control_hover))
            .child(title)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.code_pane != pane {
                    if this.code_pane == CodePane::Css {
                        this.commit_css(cx);
                    } else {
                        this.commit_js(cx);
                    }
                    this.code_pane = pane;
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn javascript_warning(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .debug_selector(|| "boost-js-warning".into())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(space::M))
            .p(px(space::L))
            .rounded(px(ardia_theme::tokens::radius::tile()))
            .bg(p.group_fill)
            .border(px(0.5))
            .border_color(p.group_border)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child("JavaScript runs on every page this Boost covers"),
            )
            .child(
                div()
                    .text_size(px(type_size::small()))
                    .text_color(p.text_secondary)
                    .child("Lets it run code that no one has reviewed. Add only code you trust. A Boost with JavaScript can't be shared."),
            )
            .child(
                PushButton::new("boost-allow-js", "Allow JavaScript", p)
                    .kind(ButtonKind::Plain)
                    .on_click(cx.listener(|_, _, _, cx| {
                        JAVASCRIPT_ALLOWED.store(true, Ordering::Relaxed);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    pub(super) fn code_section(
        &self,
        stored: &Boost,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let js_open = JAVASCRIPT_ALLOWED.load(Ordering::Relaxed) || !stored.js.is_empty();
        let body = match self.code_pane {
            CodePane::Css => code_field(&self.css, tokens::CODE_HEIGHT, p),
            CodePane::Js if js_open => code_field(&self.js, tokens::CODE_HEIGHT, p),
            CodePane::Js => self.javascript_warning(p, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(space::S))
                    .child(self.pane_button("boost-pane-css", "CSS", CodePane::Css, p, cx))
                    .child(self.pane_button("boost-pane-js", "JS", CodePane::Js, p, cx)),
            )
            .child(body)
            .into_any_element()
    }
}
