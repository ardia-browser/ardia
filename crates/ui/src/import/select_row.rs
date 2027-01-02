use gpui::{AnyElement, App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*};
use theme::tokens::{TypeSize, space};

use super::ImportWindowView;
use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::primitives::controls::{
    CHECK_BOX, Checkbox, badge_corner, focus_ring, keyboard_focus, keyboard_only,
};
use crate::scale::px;

#[derive(IntoElement)]
struct SelectRow {
    p: Palette,
    emit: Emit,
    key: String,
    on: bool,
    leading: AnyElement,
    title: String,
    subtitle: Option<String>,
    toggle: Msg,
}

pub(super) fn select_row(
    view: &ImportWindowView,
    key: String,
    on: bool,
    leading: AnyElement,
    title: String,
    subtitle: Option<String>,
    toggle: Msg,
) -> AnyElement {
    SelectRow {
        p: view.look.p,
        emit: view.emit.clone(),
        key,
        on,
        leading,
        title,
        subtitle,
        toggle,
    }
    .into_any_element()
}

impl RenderOnce for SelectRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        let key = self.key;
        let id = SharedString::from(key.clone());
        let boxed = format!("{key}-box");
        let focus = keyboard_focus(&id.clone().into(), true, window, cx);
        let ring = focus
            .is_focused(window)
            .then(|| focus_ring(p.form_accent, badge_corner(CHECK_BOX), false));
        keyboard_only(Checkbox::list_row(id, self.title.clone(), self.on), &focus)
            .debug_selector(move || key)
            .items_center()
            .gap(px(space::L))
            .on_click(self.emit.click(self.toggle))
            .child({
                let selector = boxed.clone();
                div()
                    .relative()
                    .debug_selector(move || selector)
                    .child(Checkbox::new(SharedString::from(boxed), self.on, "", &p))
                    .children(ring)
            })
            .child(self.leading)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(TypeSize::Body.points()))
                            .child(SharedString::from(self.title)),
                    )
                    .when_some(self.subtitle, |this, subtitle| {
                        this.child(
                            div()
                                .text_size(px(TypeSize::Caption.points()))
                                .text_color(p.text_secondary)
                                .child(SharedString::from(subtitle)),
                        )
                    }),
            )
    }
}
