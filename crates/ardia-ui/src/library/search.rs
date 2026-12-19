use gpui::{
    AnyElement, App, Context, Entity, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Subscription, Window, div, prelude::*,
};

use crate::library::model::{ExitCause, LibraryFocus, LibraryMsg, LibraryUi, Section};
use crate::library::panel::{Scope, first_key, focus_of, search_height};
use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::primitives::controls::{IconButton, TabControl};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::text_input::{InputEvent, InputStyle, SubmitKind, TextInput, focus_input};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const RADIUS: f32 = 10.0;
pub const GLYPH: f32 = 12.0;

pub fn radius() -> f32 {
    ardia_theme::theme_look::themed_radius("row").unwrap_or(RADIUS)
}
pub const GLYPH_BOX: f32 = 16.0;
pub const SIDE_PAD: f32 = 10.0;
pub const END_PAD: f32 = 4.0;
pub const CLEAR: f32 = 20.0;

pub fn placeholder(section: Section) -> &'static str {
    match section {
        Section::Media => "Search Media",
        Section::Downloads => "Search Downloads",
        Section::Profiles => "Search Profiles",
        Section::History => "Search History",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldAction {
    Clear,
    Close,
    EnterList,
}

pub fn field_action(event: &InputEvent, query: &str) -> Option<FieldAction> {
    match event {
        InputEvent::Cancel if query.is_empty() => Some(FieldAction::Close),
        InputEvent::Cancel => Some(FieldAction::Clear),
        InputEvent::Down | InputEvent::Submit(SubmitKind::Plain) => Some(FieldAction::EnterList),
        InputEvent::Changed { .. } | InputEvent::Submit(_) | InputEvent::Up | InputEvent::Tab => {
            None
        }
    }
}

pub struct SearchBox {
    input: Entity<TextInput>,
    placeholder: SharedString,
    _events: Subscription,
}

fn style(p: &Palette) -> InputStyle {
    InputStyle {
        text: p.text,
        placeholder: p.placeholder,
        caret: p.caret,
        selection: p.selection,
        font_size: type_size::body(),
        weight: FontWeight::NORMAL,
    }
}

fn enter_list(window_key: &str, emit: &Emit, window: &mut Window, cx: &mut App) {
    let Some(first) = first_key(window_key) else {
        return;
    };
    emit.send(Msg::Library(LibraryMsg::Cursor(Some(first))), window, cx);
    emit.send(
        Msg::Library(LibraryMsg::Focus(LibraryFocus::List)),
        window,
        cx,
    );
    if let Some(handle) = focus_of(window_key, Scope::List) {
        window.focus(&handle, cx);
    }
}

impl SearchBox {
    fn new(
        placeholder: SharedString,
        p: Palette,
        emit: Emit,
        window_key: String,
        window: &mut Window,
        cx: &mut Context<SearchBox>,
    ) -> SearchBox {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder.clone(), cx);
            input.set_style(style(&p), cx);
            input
        });
        let events = cx.subscribe_in(
            &input,
            window,
            move |_: &mut SearchBox, input, event: &InputEvent, window, cx| {
                let query = input.read(cx).text().to_owned();
                if let InputEvent::Changed { .. } = event {
                    emit.send(
                        Msg::Library(LibraryMsg::Query(SharedString::from(query))),
                        window,
                        cx,
                    );
                    emit.send(
                        Msg::Library(LibraryMsg::Focus(LibraryFocus::Search)),
                        window,
                        cx,
                    );
                    return;
                }
                match field_action(event, &query) {
                    Some(FieldAction::Clear) => {
                        input.update(cx, |input, cx| input.set_text("", false, cx));
                        emit.send(
                            Msg::Library(LibraryMsg::Query(SharedString::default())),
                            window,
                            cx,
                        );
                    }
                    Some(FieldAction::Close) => {
                        emit.send(
                            Msg::Library(LibraryMsg::Focus(LibraryFocus::Search)),
                            window,
                            cx,
                        );
                        emit.send(
                            Msg::Library(LibraryMsg::Close(ExitCause::Escape)),
                            window,
                            cx,
                        );
                    }
                    Some(FieldAction::EnterList) => enter_list(&window_key, &emit, window, cx),
                    None => {}
                }
            },
        );
        SearchBox {
            input,
            placeholder,
            _events: events,
        }
    }
}

#[derive(IntoElement)]
pub struct SearchField {
    window_key: String,
    query: SharedString,
    placeholder: SharedString,
    p: Palette,
    emit: Emit,
    trailing: Vec<AnyElement>,
}

impl RenderOnce for SearchField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SearchField {
            window_key,
            query,
            placeholder,
            p,
            emit,
            trailing,
        } = self;
        let state_key = SharedString::from(format!("library-search:{window_key}"));
        let state = window.use_keyed_state(state_key, cx, {
            let placeholder = placeholder.clone();
            let emit = emit.clone();
            move |window, cx| SearchBox::new(placeholder, p, emit, window_key, window, cx)
        });
        let input = state.read(cx).input.clone();
        let stale_placeholder = state.read(cx).placeholder != placeholder;
        if stale_placeholder {
            state.update(cx, |state, cx| {
                state.placeholder = placeholder.clone();
                state.input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder.clone(), cx)
                });
            });
        }
        input.update(cx, |input, cx| {
            input.set_style(style(&p), cx);
            if input.text() != query.as_ref() {
                input.set_text(query.to_string(), false, cx);
            }
        });
        let typed = !query.is_empty();
        div()
            .id("library-search")
            .debug_selector(|| "library-search".into())
            .h(px(search_height()))
            .w_full()
            .rounded(px(radius()))
            .map(|this| TabControl::hover_wash(this, p.tab_hover))
            .pl(px(SIDE_PAD))
            .pr(px(END_PAD))
            .flex()
            .items_center()
            .gap(px(space::S))
            .on_click({
                let input = input.clone();
                let emit = emit.clone();
                move |_, window, cx| {
                    emit.send(
                        Msg::Library(LibraryMsg::Focus(LibraryFocus::Search)),
                        window,
                        cx,
                    );
                    focus_input(&input, window, cx)
                }
            })
            .child(
                div()
                    .flex_none()
                    .size(px(GLYPH_BOX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(Icon::Search, GLYPH, p.text_secondary)),
            )
            .child(
                div()
                    .id("library-search-text")
                    .debug_selector(|| "library-search-text".into())
                    .flex_1()
                    .min_w_0()
                    .cursor_text()
                    .child(input.clone()),
            )
            .when(typed, |this| {
                this.child(
                    IconButton::new("library-search-clear", Icon::XMark, &p)
                        .symbol_name("xmark.circle.fill")
                        .square(
                            crate::library::views::button_box(),
                            crate::library::views::button_radius(),
                        )
                        .glyph(GLYPH)
                        .color(p.text_tertiary)
                        .label("Clear Search")
                        .on_click(move |_, window, cx| {
                            input.update(cx, |input, cx| input.set_text("", false, cx));
                            emit.send(
                                Msg::Library(LibraryMsg::Query(SharedString::default())),
                                window,
                                cx,
                            );
                            focus_input(&input, window, cx);
                        }),
                )
            })
            .children(trailing)
    }
}

pub fn field(c: &Chrome, ui: &LibraryUi, section: Section) -> AnyElement {
    SearchField {
        window_key: c.window.id.as_str().to_owned(),
        query: ui.query.clone(),
        placeholder: SharedString::new_static(placeholder(section)),
        p: *c.p,
        emit: c.emit.clone(),
        trailing: crate::library::views::profile_filter(c, ui)
            .into_iter()
            .chain(
                (section != Section::Profiles)
                    .then(|| crate::library::views::view_toggle(c, section)),
            )
            .collect(),
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_section_names_what_it_searches() {
        assert_eq!(placeholder(Section::Media), "Search Media");
        assert_eq!(placeholder(Section::Downloads), "Search Downloads");
        assert_eq!(placeholder(Section::History), "Search History");
    }

    #[test]
    fn escape_clears_a_query_first_then_closes() {
        assert_eq!(
            field_action(&InputEvent::Cancel, "cat"),
            Some(FieldAction::Clear)
        );
        assert_eq!(
            field_action(&InputEvent::Cancel, ""),
            Some(FieldAction::Close)
        );
    }

    #[test]
    fn only_plain_return_or_down_enters_the_list() {
        assert_eq!(
            field_action(&InputEvent::Down, ""),
            Some(FieldAction::EnterList)
        );
        assert_eq!(
            field_action(&InputEvent::Submit(SubmitKind::Plain), "a"),
            Some(FieldAction::EnterList)
        );
        assert_eq!(
            field_action(&InputEvent::Submit(SubmitKind::Shift), "a"),
            None
        );
        assert_eq!(
            field_action(&InputEvent::Submit(SubmitKind::Alternate), "a"),
            None
        );
        assert_eq!(field_action(&InputEvent::Up, "a"), None);
    }
}
