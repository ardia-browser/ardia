use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, IntoElement, ParentElement, Render,
    Styled, Subscription, Window, div, prelude::*,
};
use state::boosts::{Boost, boost_code_from_link, decode_boost};
use state::{Action, ProfileId, WindowId};

use crate::boosts::code::code_field;
use crate::boosts::describe::{boost_changes, site_line};
use crate::boosts::editor::code_style;
use crate::boosts::selectable;
use crate::boosts::tokens;
use crate::host::UiHost;
use crate::look::{Look, Palette};
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::sheets::{dialog_actions, dialog_title};
use crate::primitives::text_input::{InputEvent, TextInput};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

pub const TITLE: &str = "Import Boost";
pub const TEXT: &str =
    "Paste a share code or a link from ardia.dev. You'll see what it changes before it's added.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportEvent {
    Close,
}

impl EventEmitter<ImportEvent> for ImportView {}

pub fn previewed(text: &str) -> Option<Result<Boost, String>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(decode_boost(boost_code_from_link(text).unwrap_or(text)))
}

pub struct ImportView {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    profile: ProfileId,
    input: Entity<TextInput>,
    _subscription: Subscription,
}

impl ImportView {
    pub fn new(
        host: Arc<dyn UiHost>,
        window_id: WindowId,
        profile: ProfileId,
        code: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new("ardia-boost:1:…", cx).multiline());
        input.update(cx, |input, cx| {
            input.set_text(code.unwrap_or_default(), false, cx);
            input.set_checks_spelling(false, cx);
        });
        crate::primitives::text_input::focus_input(&input, window, cx);
        let subscription = cx.subscribe(&input, |_, _, event: &InputEvent, cx| match event {
            InputEvent::Changed { .. } => cx.notify(),
            InputEvent::Cancel => cx.emit(ImportEvent::Close),
            _ => {}
        });
        ImportView {
            host,
            window_id,
            profile,
            input,
            _subscription: subscription,
        }
    }

    fn look(&self, window: &Window) -> Look {
        let state = self.host.store().snapshot();
        Look::new(&state, self.window_id.as_str(), window.appearance())
    }

    fn add(&mut self, boost: &Boost, cx: &mut Context<Self>) {
        self.host.dispatch(Action::ImportBoost {
            profile: self.profile.clone(),
            boost: Box::new(Boost::imported(boost, None, 0.0)),
        });
        cx.emit(ImportEvent::Close);
    }

    fn preview(boost: &Boost, p: &Palette) -> AnyElement {
        let changes = boost_changes(boost);
        let lines = if changes.is_empty() {
            vec!["Doesn't change anything".to_owned()]
        } else {
            changes
        };
        div()
            .debug_selector(|| "boost-import-preview".into())
            .mt(px(space::L))
            .p(px(space::L))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .rounded(px(theme::tokens::radius::tile()))
            .bg(p.group_fill)
            .border(px(0.5))
            .border_color(p.group_border)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(boost.name.clone()),
            )
            .when(!boost.author.is_empty(), |this| {
                this.child(
                    div()
                        .text_size(px(type_size::small()))
                        .text_color(p.text_secondary)
                        .child(format!("By {}", boost.author)),
                )
            })
            .child(
                div()
                    .text_size(px(type_size::small()))
                    .text_color(p.text_secondary)
                    .child(format!(
                        "Applies to {}",
                        site_line(&boost.domain, boost.subdomains)
                    )),
            )
            .child(
                div()
                    .mt(px(space::XS))
                    .flex()
                    .flex_col()
                    .gap(px(space::XXS))
                    .text_size(px(type_size::small()))
                    .children(lines.into_iter().map(|line| format!("• {line}"))),
            )
            .into_any_element()
    }
}

impl Render for ImportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look(window);
        let p = look.p;
        self.input
            .update(cx, |input, cx| input.set_style(code_style(&look), cx));
        let result = previewed(self.input.read(cx).text());
        let boost = result
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .cloned();
        let error = result.and_then(Result::err);
        let add = boost.clone();
        div()
            .debug_selector(|| "boost-import".into())
            .flex()
            .flex_col()
            .child(dialog_title(TITLE, None, None, &p))
            .child(
                div()
                    .mt(px(space::S))
                    .mb(px(space::L))
                    .text_size(px(type_size::small()))
                    .text_color(p.text_secondary)
                    .child(TEXT),
            )
            .child(code_field(&self.input, tokens::IMPORT_CODE_HEIGHT, &p))
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .debug_selector(|| "boost-import-error".into())
                        .mt(px(space::ML))
                        .text_size(px(type_size::small()))
                        .text_color(p.destructive)
                        .child(error),
                )
            })
            .children(boost.as_ref().map(|boost| Self::preview(boost, &p)))
            .child(dialog_actions(
                None,
                None,
                [
                    selectable(
                        "boost-import-cancel",
                        PushButton::new("boost-import-cancel", "Cancel", &p)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ImportEvent::Close))),
                    ),
                    selectable(
                        "boost-import-add",
                        PushButton::new("boost-import-add", "Add Boost", &p)
                            .kind(ButtonKind::Primary)
                            .disabled(boost.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(boost) = &add {
                                    this.add(boost, cx);
                                }
                            })),
                    ),
                ],
                &p,
            ))
    }
}
