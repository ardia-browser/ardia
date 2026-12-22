use gpui::{AnyElement, ParentElement, SharedString, Styled, div, prelude::*};

use super::gesture::Gesture;
use super::image::ImageThemeButton;
use super::{Options, ThemeEditor, label};
use crate::primitives::controls::Toggle;
use crate::primitives::tokens::space;
use crate::scale::px;

impl ThemeEditor {
    pub(super) fn color_controls(
        &self,
        gesture: &Gesture,
        options: gpui::Entity<Options>,
    ) -> AnyElement {
        let look = &self.theme.look;
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(self.hex_entry(gesture))
            .child(self.lightness(gesture))
            .when(look.stops.len() > 1, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label("Link colors", &self.p))
                        .child(
                            Toggle::new(
                                SharedString::from(format!("{}-link", self.id)),
                                !gesture.independent,
                                &self.p,
                            )
                            .label("Link colors")
                            .native(self.native_form)
                            .on_toggle(move |linked, window, cx| {
                                options.update(cx, |o, _| o.independent = !linked);
                                window.refresh();
                            }),
                        ),
                )
            })
            .child(ImageThemeButton {
                subject: self.subject.clone(),
                host: self.host.clone(),
                change: self.on_change.clone(),
                p: self.p,
            })
            .into_any_element()
    }
}
