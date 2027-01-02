use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*};
use state::boosts::{Boost, BoostPatch};

use crate::boosts::describe::plural;
use crate::boosts::editor::BoostEditorView;
use crate::boosts::selectable;
use crate::boosts::tokens;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton, StepperButton};
use crate::primitives::icons::Icon;
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

impl BoostEditorView {
    pub(super) fn toggle_zap(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tab.clone() else { return };
        self.zapping = !self.zapping;
        self.pick = None;
        self.level = 0;
        self.asked_related = false;
        if self.zapping {
            self.host.boost_zap_start(tab);
        } else {
            self.host.boost_zap_stop(tab);
        }
        cx.notify();
    }

    pub(super) fn poll_zap(&mut self, _stored: &Boost, _cx: &mut Context<Self>) {
        let (true, Some(tab)) = (self.zapping, self.tab.as_ref()) else {
            return;
        };
        if let Some(pick) = self.host.take_zap_pick(tab) {
            if !self.asked_related {
                self.level = 0;
            }
            self.asked_related = false;
            self.pick = Some(pick);
        }
    }

    fn relate(&mut self, level: u32, cx: &mut Context<Self>) {
        let Some(tab) = self.tab.clone() else { return };
        self.asked_related = true;
        self.level = level;
        self.host.boost_zap_related(tab, level);
        cx.notify();
    }

    fn zap_pick(&mut self, cx: &mut Context<Self>) {
        let (Some(pick), Some(stored)) = (self.pick.take(), self.stored()) else {
            return;
        };
        self.counts.insert(pick.selector.clone(), pick.matches);
        if !stored.zaps.contains(&pick.selector) {
            let mut zaps = stored.zaps;
            zaps.push(pick.selector);
            self.dispatch(BoostPatch {
                zaps: Some(zaps),
                ..BoostPatch::default()
            });
        }
        cx.notify();
    }

    fn cancel_pick(&mut self, cx: &mut Context<Self>) {
        self.pick = None;
        if let Some(tab) = self.tab.clone() {
            self.host.boost_zap_stop(tab.clone());
            self.host.boost_zap_start(tab);
        }
        cx.notify();
    }

    fn undo_zap(&mut self, selector: &str, cx: &mut Context<Self>) {
        let Some(stored) = self.stored() else { return };
        let zaps: Vec<String> = stored
            .zaps
            .into_iter()
            .filter(|zap| zap != selector)
            .collect();
        self.dispatch(BoostPatch {
            zaps: Some(zaps),
            ..BoostPatch::default()
        });
        cx.notify();
    }

    fn zap_picker(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let card = div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .p(px(space::L))
            .rounded(px(theme::tokens::radius::tile()))
            .bg(p.group_fill)
            .border(px(0.5))
            .border_color(p.group_border);
        let Some(pick) = &self.pick else {
            return card
                .debug_selector(|| "boost-zap-prompt".into())
                .child(
                    div()
                        .text_size(px(type_size::small()))
                        .text_color(p.text_secondary)
                        .child("Click an element on the page to hide it."),
                )
                .into_any_element();
        };
        let level = self.level;
        let last = pick.levels.len().saturating_sub(1) as u32;
        card.debug_selector(|| "boost-zap-pick".into())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .child(plural(pick.matches as usize, "element")),
                    )
                    .child(
                        StepperButton::new(
                            "boost-zap-fewer",
                            Icon::Minus,
                            "Fewer related elements",
                            p,
                        )
                        .disabled(level == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.relate(level.saturating_sub(1), cx)
                        })),
                    )
                    .child(
                        StepperButton::new("boost-zap-more", Icon::Plus, "All related elements", p)
                            .disabled(level >= last)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.relate(level + 1, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(space::S))
                    .child(selectable(
                        "boost-zap-confirm",
                        PushButton::new("boost-zap-confirm", "Zap", p)
                            .kind(ButtonKind::Primary)
                            .on_click(cx.listener(|this, _, _, cx| this.zap_pick(cx))),
                    ))
                    .child(selectable(
                        "boost-zap-cancel",
                        PushButton::new("boost-zap-cancel", "Cancel", p)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_pick(cx))),
                    )),
            )
            .into_any_element()
    }

    fn zap_chip(
        &self,
        index: usize,
        selector: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = match self.counts.get(selector) {
            Some(count) => format!("Hid {}", plural(*count as usize, "element")),
            None => format!("Hid {selector}"),
        };
        let selector = selector.to_owned();
        div()
            .h(px(tokens::CHIP_HEIGHT))
            .px(px(space::L))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S))
            .rounded(px(theme::tokens::radius::control()))
            .bg(p.group_fill)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(type_size::small()))
                    .child(title),
            )
            .child(
                PushButton::new(("boost-zap-undo", index), "Undo", p)
                    .kind(ButtonKind::Link)
                    .on_click(cx.listener(move |this, _, _, cx| this.undo_zap(&selector, cx))),
            )
            .into_any_element()
    }

    pub(super) fn zap_section(
        &self,
        stored: &Boost,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if self.zapping {
            rows.push(self.zap_picker(p, cx));
        }
        rows.push(
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .children(
                    stored
                        .zaps
                        .iter()
                        .enumerate()
                        .map(|(index, selector)| self.zap_chip(index, selector, p, cx)),
                )
                .into_any_element(),
        );
        rows
    }
}
