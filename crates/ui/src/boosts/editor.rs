use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, EventEmitter, Focusable, FontWeight,
    IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString, Styled, Subscription,
    Window, div, prelude::*,
};
use state::boosts::{BOOST_SHARED, Boost, BoostColors, BoostPatch, encode_boost, share_link};
use state::{Action, ProfileId, TabId, WindowId};

use crate::boosts::code::CodePane;
use crate::boosts::colors::Grab;
use crate::boosts::tokens;
use crate::host::{Confirmation, UiHost};
use crate::look::{Look, Palette};
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput, text_field_style};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use crate::site::model::ZapPick;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    Done,
    Gone,
}

impl EventEmitter<EditorEvent> for BoostEditorView {}

pub struct Typed {
    pub name: String,
    pub css: String,
    pub js: String,
}

pub struct BoostEditorView {
    pub(super) host: Arc<dyn UiHost>,
    pub(super) window_id: WindowId,
    pub(super) profile: ProfileId,
    pub(super) id: String,
    pub(super) tab: Option<TabId>,
    pub(super) name: Entity<TextInput>,
    pub(super) css: Entity<TextInput>,
    pub(super) js: Entity<TextInput>,
    pub(super) search: Entity<TextInput>,
    pub(super) synced: Typed,
    pub(super) styled_dark: Option<bool>,
    pub(super) draft_colors: Option<Option<BoostColors>>,
    pub(super) advanced: bool,
    pub(super) code_pane: CodePane,
    pub(super) zapping: bool,
    pub(super) pick: Option<ZapPick>,
    pub(super) level: u32,
    pub(super) asked_related: bool,
    pub(super) counts: HashMap<String, u32>,
    pub(super) copied: bool,
    pub(super) gone_sent: bool,
    pub(super) wheel: Rc<Cell<Bounds<Pixels>>>,
    pub(super) grab: Rc<Cell<Grab>>,
    _subscriptions: Vec<Subscription>,
}

pub fn code_style(look: &Look) -> InputStyle {
    InputStyle {
        font_size: type_size::small(),
        ..text_field_style(look)
    }
}

impl BoostEditorView {
    pub fn new(
        host: Arc<dyn UiHost>,
        window_id: WindowId,
        profile: ProfileId,
        id: String,
        tab: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = host.store().snapshot();
        let stored = state
            .boosts_of(&profile)
            .iter()
            .find(|boost| boost.id == id)
            .cloned();
        let synced = stored.as_ref().map_or_else(
            || Typed {
                name: String::new(),
                css: String::new(),
                js: String::new(),
            },
            |boost| Typed {
                name: boost.name.clone(),
                css: boost.css.clone(),
                js: boost.js.clone(),
            },
        );
        let placeholder = stored
            .as_ref()
            .map_or_else(String::new, |boost| boost.domain.clone());
        let name = cx.new(|cx| TextInput::new(placeholder, cx));
        let css = cx.new(|cx| TextInput::new("your css", cx).multiline());
        let js = cx.new(|cx| {
            TextInput::new(
                "your javascript here\n\nBoosts with JavaScript can't be shared",
                cx,
            )
            .multiline()
        });
        let search = cx.new(|cx| TextInput::new("Search Google Fonts", cx));
        for (input, text) in [
            (&name, &synced.name),
            (&css, &synced.css),
            (&js, &synced.js),
        ] {
            input.update(cx, |input, cx| {
                input.set_text(text.clone(), false, cx);
                input.set_checks_spelling(false, cx);
            });
        }
        let focus = |input: &Entity<TextInput>, cx: &App| input.read(cx).focus_handle(cx);
        let (name_focus, css_focus, js_focus) = (focus(&name, cx), focus(&css, cx), focus(&js, cx));
        let subscriptions = vec![
            cx.on_blur(&name_focus, window, |this, _, cx| this.commit_name(cx)),
            cx.on_blur(&css_focus, window, |this, _, cx| this.commit_css(cx)),
            cx.on_blur(&js_focus, window, |this, _, cx| this.commit_js(cx)),
            cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Submit(_)) {
                    this.commit_name(cx);
                }
            }),
            cx.subscribe(&css, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Changed { .. }) {
                    this.preview(cx);
                }
            }),
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Changed { .. } => cx.notify(),
                InputEvent::Submit(_) => this.pick_first_google_font(cx),
                InputEvent::Cancel => this.search.update(cx, |input, cx| {
                    input.set_text("", false, cx);
                }),
                _ => {}
            }),
            cx.on_release(|this, _| this.finish_without_cx()),
        ];
        BoostEditorView {
            host,
            window_id,
            profile,
            id,
            tab,
            name,
            css,
            js,
            search,
            synced,
            styled_dark: None,
            draft_colors: None,
            advanced: false,
            code_pane: CodePane::Css,
            zapping: false,
            pick: None,
            level: 0,
            asked_related: false,
            counts: HashMap::new(),
            copied: false,
            gone_sent: false,
            wheel: Rc::new(Cell::new(Bounds::default())),
            grab: Rc::new(Cell::new(Grab::Primary)),
            _subscriptions: subscriptions,
        }
    }

    pub fn boost_id(&self) -> &str {
        &self.id
    }

    pub fn tab(&self) -> Option<&TabId> {
        self.tab.as_ref()
    }

    pub(super) fn stored(&self) -> Option<Boost> {
        self.host
            .store()
            .snapshot()
            .boosts_of(&self.profile)
            .iter()
            .find(|boost| boost.id == self.id)
            .cloned()
    }

    pub(super) fn dispatch(&self, patch: BoostPatch) {
        self.host.dispatch(Action::UpdateBoost {
            profile: self.profile.clone(),
            id: self.id.clone(),
            patch: Box::new(patch),
        });
    }

    fn look(&self, window: &Window) -> Look {
        let state = self.host.store().snapshot();
        Look::new(&state, self.window_id.as_str(), window.appearance())
    }

    pub(super) fn preview(&self, cx: &App) {
        let (Some(tab), Some(mut boost)) = (self.tab.clone(), self.stored()) else {
            return;
        };
        if let Some(colors) = self.draft_colors {
            boost.colors = colors;
        }
        boost.css = self.css.read(cx).text().to_owned();
        self.host.preview_boost(tab, boost);
    }

    pub(super) fn clear_preview(&self) {
        if let Some(tab) = self.tab.clone() {
            self.host.clear_boost_preview(tab);
        }
    }

    pub(super) fn set_colors(
        &mut self,
        colors: Option<BoostColors>,
        settle: bool,
        cx: &mut Context<Self>,
    ) {
        if settle {
            self.draft_colors = None;
            self.dispatch(BoostPatch {
                colors: Some(colors),
                ..BoostPatch::default()
            });
            self.clear_preview();
        } else {
            self.draft_colors = Some(colors);
            self.preview(cx);
        }
        cx.notify();
    }

    pub(super) fn settle(&mut self, cx: &mut Context<Self>) {
        if let Some(colors) = self.draft_colors {
            self.set_colors(colors, true, cx);
        }
    }

    fn commit_name(&mut self, cx: &mut Context<Self>) {
        let Some(stored) = self.stored() else { return };
        let typed = self.name.read(cx).text().trim().to_owned();
        if typed.is_empty() {
            self.name
                .update(cx, |input, cx| input.set_text(stored.name, false, cx));
        } else if typed != stored.name {
            self.dispatch(BoostPatch {
                name: Some(typed),
                ..BoostPatch::default()
            });
        }
    }

    pub(super) fn commit_css(&mut self, cx: &mut Context<Self>) {
        let typed = self.css.read(cx).text().to_owned();
        if self.stored().is_some_and(|stored| stored.css != typed) {
            self.dispatch(BoostPatch {
                css: Some(typed),
                ..BoostPatch::default()
            });
        }
        self.clear_preview();
    }

    pub(super) fn commit_js(&mut self, cx: &mut Context<Self>) {
        let typed = self.js.read(cx).text().to_owned();
        if self.stored().is_some_and(|stored| stored.js != typed) {
            self.dispatch(BoostPatch {
                js: Some(typed),
                ..BoostPatch::default()
            });
        }
    }

    pub fn finish(&mut self, cx: &mut Context<Self>) {
        self.commit_name(cx);
        self.commit_css(cx);
        self.commit_js(cx);
        self.settle(cx);
        self.finish_without_cx();
    }

    fn finish_without_cx(&mut self) {
        self.clear_preview();
        if self.zapping
            && let Some(tab) = self.tab.clone()
        {
            self.host.boost_zap_stop(tab);
        }
        self.zapping = false;
    }

    fn sync(&mut self, stored: &Boost, look: &Look, cx: &mut Context<Self>) {
        let dark = look.dark;
        if self.styled_dark != Some(dark) {
            self.styled_dark = Some(dark);
            let (field, code) = (text_field_style(look), code_style(look));
            for (input, style) in [
                (&self.name, field),
                (&self.search, field),
                (&self.css, code),
                (&self.js, code),
            ] {
                input.update(cx, |input, cx| input.set_style(style, cx));
            }
        }
        for (input, shown, now) in [
            (&self.name, &mut self.synced.name, &stored.name),
            (&self.css, &mut self.synced.css, &stored.css),
            (&self.js, &mut self.synced.js, &stored.js),
        ] {
            if shown != now {
                if input.read(cx).text() == shown.as_str() {
                    let text = now.clone();
                    input.update(cx, |input, cx| input.set_text(text, false, cx));
                }
                *shown = now.clone();
            }
        }
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        let Some(code) = self.stored().and_then(|boost| encode_boost(&boost)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(share_link(&code)));
        telemetry::counts::count(BOOST_SHARED);
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(tokens::COPIED_MS))
                .await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ask(
        &mut self,
        question: Confirmation,
        then: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let answer = self
            .host
            .confirm_in_window(self.window_id.clone(), question);
        cx.spawn(async move |this, cx| {
            if answer.await.unwrap_or(false) {
                this.update(cx, then).ok();
            }
        })
        .detach();
    }

    fn reset_now(&mut self, cx: &mut Context<Self>) {
        self.draft_colors = None;
        self.dispatch(BoostPatch::reset());
        self.clear_preview();
        cx.notify();
    }

    fn delete_now(&mut self, cx: &mut Context<Self>) {
        self.finish_without_cx();
        self.draft_colors = None;
        self.host.dispatch(Action::DeleteBoost {
            profile: self.profile.clone(),
            id: self.id.clone(),
        });
        self.gone_sent = true;
        cx.emit(EditorEvent::Gone);
    }

    fn footer(&self, stored: &Boost, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let has_js = !stored.js.trim().is_empty();
        let name = stored.name.clone();
        div()
            .p(px(tokens::PAD))
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::M))
                    .child(
                        PushButton::new(
                            "boost-share",
                            if self.copied { "Link Copied" } else { "Share" },
                            p,
                        )
                        .disabled(has_js)
                        .on_click(cx.listener(|this, _, _, cx| this.share(cx))),
                    )
                    .child(
                        PushButton::new("boost-reset", "Reset…", p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.ask(
                                    Confirmation {
                                        title: "Reset this Boost?".to_owned(),
                                        message: "Its colours, font, text settings, hidden elements and code are cleared.".to_owned(),
                                        confirm: "Reset".to_owned(),
                                        destructive: true,
                                    },
                                    Self::reset_now,
                                    cx,
                                )
                            },
                        )),
                    )
                    .child(
                        PushButton::new("boost-delete", "Delete…", p)
                            .kind(ButtonKind::Destructive)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ask(
                                    Confirmation {
                                        title: format!("Delete “{name}”?"),
                                        message: "Deleting a Boost can't be undone.".to_owned(),
                                        confirm: "Delete".to_owned(),
                                        destructive: true,
                                    },
                                    Self::delete_now,
                                    cx,
                                )
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        PushButton::new("boost-done", "Done", p)
                            .kind(ButtonKind::Primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.finish(cx);
                                cx.emit(EditorEvent::Done);
                            })),
                    ),
            )
            .when(has_js, |this| {
                this.child(
                    div()
                        .text_size(px(type_size::caption()))
                        .text_color(p.text_secondary)
                        .child("Boosts with JavaScript can't be shared."),
                )
            })
            .into_any_element()
    }
}

pub fn section(title: &'static str, p: &Palette, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::M))
        .child(
            div()
                .text_size(px(type_size::small()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_secondary)
                .child(SharedString::new_static(title)),
        )
        .children(children)
        .into_any_element()
}

impl Render for BoostEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(stored) = self.stored() else {
            if !self.gone_sent {
                self.gone_sent = true;
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |_, cx| cx.emit(EditorEvent::Gone)));
            }
            return div().into_any_element();
        };
        let look = self.look(window);
        let p = look.p;
        self.sync(&stored, &look, cx);
        self.poll_zap(&stored, cx);
        let shown_colors = self.draft_colors.unwrap_or(stored.colors);
        let zap_open = self.zapping || !stored.zaps.is_empty();
        let header = div()
            .h(px(tokens::HEADER_HEIGHT))
            .pl(px(tokens::PAD))
            .pr(px(space::M))
            .flex()
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(space::M))
            .child(crate::icon_picker::symbols::symbol(
                self.host.as_ref(),
                "paintbrush.fill",
                13.0,
                18.0,
                crate::icon_picker::symbols::SymbolWeight::Regular,
                p.icon,
            ))
            .child(
                crate::primitives::controls::text_field_box(&p, false)
                    .debug_selector(|| "boost-name".into())
                    .flex_1()
                    .child(div().flex_1().min_w_0().child(self.name.clone())),
            );
        let body = div()
            .id("boost-editor-scroll")
            .max_h(px(tokens::SCROLL_MAX))
            .overflow_y_scroll()
            .p(px(tokens::PAD))
            .flex()
            .flex_col()
            .gap(px(tokens::SECTION_GAP))
            .child(section(
                "Site",
                &p,
                vec![self.site_section(&stored, &p, cx)],
            ))
            .child(section(
                "Colors",
                &p,
                vec![self.colors_section(shown_colors, &p, cx)],
            ))
            .child(section("Text", &p, self.text_section(&stored, &p, cx)))
            .when(zap_open, |this| {
                this.child(section("Zap", &p, self.zap_section(&stored, &p, cx)))
            })
            .child(section(
                "Code",
                &p,
                vec![self.code_section(&stored, &p, cx)],
            ));
        let divider = || div().h(px(0.5)).w_full().flex_none().bg(p.divider);
        div()
            .id("boost-editor")
            .debug_selector(|| "boost-editor".into())
            .w(px(tokens::WIDTH))
            .flex()
            .flex_col()
            .text_color(p.text)
            .text_size(px(type_size::body()))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.settle(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.settle(cx)),
            )
            .child(header)
            .child(divider())
            .child(body)
            .child(divider())
            .child(self.footer(&stored, &p, cx))
            .into_any_element()
    }
}
