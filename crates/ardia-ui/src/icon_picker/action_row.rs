use gpui::{Context, ParentElement, Styled, div, prelude::*};

use super::{IconPickerEvent, IconPickerView, SymbolWeight, symbol, tokens};
use crate::scale::px;

impl IconPickerView {
    pub(super) fn action_row(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.actions.is_empty() {
            return None;
        }
        let p = self.p;
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(ardia_theme::tokens::space::S))
                .children(self.actions.iter().map(|action| {
                    let choice = action.choice.clone();
                    let primary = action.primary;
                    let ink = if primary { p.on_go } else { p.text };
                    let pick_image = action.title.as_ref() == "Choose Image…";
                    crate::primitives::controls::action_chip(
                        gpui::SharedString::from(format!("icon-action:{}", action.title)),
                        action.title.clone(),
                        tokens::ACTION_HEIGHT,
                        ardia_theme::tokens::capsule(tokens::ACTION_HEIGHT),
                        primary,
                        &p,
                        cx.listener(move |_, _, _, cx| {
                            if pick_image {
                                cx.emit(IconPickerEvent::PickImage);
                            } else {
                                cx.emit(IconPickerEvent::Choose(choice.clone()));
                            }
                        }),
                    )
                    .flex_1()
                    .min_w_0()
                    .when_some(action.icon, |this, name| {
                        this.child(symbol(
                            self.host.as_ref(),
                            name,
                            10.5,
                            14.,
                            SymbolWeight::Semibold,
                            ink,
                        ))
                    })
                    .child(action.title.clone())
                }))
                .into_any_element(),
        )
    }
}
