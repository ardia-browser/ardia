use std::sync::Arc;

use ardia_state::model::PageKind;
use ardia_state::tabs::Tab;
use ardia_state::{Action, TabId};
use gpui::{AnyElement, Image, ObjectFit, div, img, prelude::*};

use crate::msg::Msg;
use crate::primitives::a11y::Accessible;
use crate::primitives::tokens::type_size;
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;
use crate::window::page_overlays::window_colors;

pub const BRING_HERE_LABEL: &str = "Bring this tab to this window";

pub fn is_frozen(tab: &Tab) -> bool {
    matches!(tab.page.kind, PageKind::Frozen { .. })
}

fn still(picture: Option<Arc<Image>>) -> Option<AnyElement> {
    picture.map(|image| {
        let id = image.id;
        img(image)
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(ObjectFit::Cover)
            .debug_selector(move || format!("ardia.pagePicture:{id}"))
            .into_any_element()
    })
}

fn fallback(c: &Chrome, tab: &TabId) -> AnyElement {
    let colors = window_colors(c.look.dark);
    let title = c
        .state
        .tab(tab.as_str())
        .map(|t| t.display_title())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Tab open in another window".to_owned());
    div()
        .absolute()
        .inset_0()
        .size_full()
        .bg(colors.crashed_background)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(24.0))
        .child(
            div()
                .max_w(px(360.0))
                .truncate()
                .text_size(px(type_size::title()))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.p.text)
                .child(title),
        )
        .child(
            div()
                .text_size(px(type_size::small()))
                .text_color(c.p.text_secondary)
                .child("Open in another window — click to bring here"),
        )
        .into_any_element()
}

pub fn frozen_page(c: &Chrome, tab: &TabId, picture: Option<Arc<Image>>) -> AnyElement {
    let wash = window_colors(c.look.dark).frozen_wash;
    let has_picture = picture.is_some();
    let tab_id = tab.clone();
    let selector = format!("frozen-page:{tab_id}");
    div()
        .id("frozen-page")
        .a11y_button(BRING_HERE_LABEL)
        .debug_selector(move || selector)
        .cursor_pointer()
        .absolute()
        .inset_0()
        .size_full()
        .overflow_hidden()
        .on_click(
            c.emit
                .click(Msg::Store(Action::ActivateTab { tab: tab_id })),
        )
        .children(still(picture))
        .when(!has_picture, |this| this.child(fallback(c, tab)))
        .when(has_picture, |this| {
            this.child(div().absolute().inset_0().bg(wash))
        })
        .into_any_element()
}

pub fn bridge_layer(c: &Chrome, page: Rect, picture: Arc<Image>) -> AnyElement {
    let wash = window_colors(c.look.dark).frozen_wash;
    div()
        .absolute()
        .left(px(page.x))
        .top(px(page.y))
        .w(px(page.w))
        .h(px(page.h))
        .overflow_hidden()
        .debug_selector(|| "frozen-bridge".into())
        .children(still(Some(picture)))
        .child(div().absolute().inset_0().bg(wash))
        .into_any_element()
}
