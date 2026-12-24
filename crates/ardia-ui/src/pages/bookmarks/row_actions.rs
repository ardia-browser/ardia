use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement, Pixels, Point, RenderOnce,
    SharedString, Styled, Window, div, prelude::*,
};

use crate::look::Palette;
use crate::primitives::controls::{IconButton, ROW_GLYPH, keyboard_focus};
use crate::primitives::icons::Icon;
use crate::scale::px;

type OpenRowMenu = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct RowMoreButton {
    index: usize,
    id: SharedString,
    visible: bool,
    p: Palette,
    on_open: OpenRowMenu,
}

impl RenderOnce for RowMoreButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = ardia_theme::tokens::icon_button::L;
        let focus_id = ElementId::Name(SharedString::from(format!(
            "bookmark-more-focus:{}",
            self.id
        )));
        let button_id = ElementId::Name(SharedString::from(format!("bookmark-more:{}", self.id)));
        let focus = keyboard_focus(&focus_id, true, window, cx);
        let focused = focus.is_focused(window);
        let on_open = self.on_open;
        div()
            .flex_none()
            .size(px(size.box_size))
            .opacity(0.)
            .when(self.visible || focused, |style| style.opacity(1.))
            .child(
                IconButton::new(button_id, Icon::Ellipsis, &self.p)
                    .selector(format!("bookmark-more-{}", self.index))
                    .size(size)
                    .glyph(ROW_GLYPH)
                    .keyboard(focus, &self.p)
                    .tooltip("More actions", &self.p)
                    .on_click(move |event, window, cx| {
                        let at = if matches!(event, ClickEvent::Keyboard(_)) {
                            window.focused_bounds().map_or_else(
                                || window.mouse_position(),
                                |bounds| bounds.bottom_left(),
                            )
                        } else {
                            window.mouse_position()
                        };
                        on_open(at, window, cx);
                    }),
            )
    }
}

pub(super) fn more_button(
    index: usize,
    id: SharedString,
    visible: bool,
    p: Palette,
    on_open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    RowMoreButton {
        index,
        id,
        visible,
        p,
        on_open: Rc::new(on_open),
    }
    .into_any_element()
}
