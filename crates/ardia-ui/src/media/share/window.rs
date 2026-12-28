use std::sync::Arc;

use ardia_state::{BrowserState, TabId, WindowId};
use ardia_theme::layout::panel;
use gpui::{AnyElement, ElementId, IntoElement, deferred, div, prelude::*};

use super::share_picker;
use crate::host::UiHost;
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::popovers::panel::header;
use crate::primitives::appear::{OriginX, Rise, rise};
use crate::primitives::controls::PagePanel;
use crate::scale::px;
use crate::window::caption_buttons::page_top_clear_of_corner;
use crate::window::chrome::Chrome;
use crate::window::overlay_layers::POPOVER_PRIORITY;
use crate::window::overlay_stage::centred_left;

pub fn asking_tab(
    host: &Arc<dyn UiHost>,
    state: &BrowserState,
    window: &WindowId,
) -> Option<TabId> {
    let peek = state.shown_peek(window.as_str()).map(|peek| &peek.tab_id);
    let active = state.active_tab(window.as_str()).map(|tab| &tab.id);
    peek.into_iter()
        .chain(active)
        .find(|tab| host.display_request(tab).is_some())
        .cloned()
}

pub fn window_picker(c: &Chrome) -> Option<AnyElement> {
    let tab = asking_tab(c.host, c.state, &c.window.id)?;
    let picker = share_picker(c, &tab)?;
    Some(
        deferred(picker)
            .with_priority(POPOVER_PRIORITY)
            .into_any_element(),
    )
}

pub(super) const CRAMPED: f32 = 280.0;

pub(super) struct Placement {
    left: f32,
    top: f32,
    pub(super) room: f32,
}

impl Placement {
    pub(super) fn of(c: &Chrome, width: f32) -> Placement {
        let page = c.layout.page();
        let left = centred_left(c.layout, page, width);
        let top = page_top_clear_of_corner(c.layout, left, width, page.y) + panel::POPOVER_MARGIN;
        let room = (page.y + page.h - panel::POPOVER_MARGIN - top).max(0.0);
        Placement { left, top, room }
    }

    pub(super) fn put(&self, picker: PagePanel, request: &str) -> AnyElement {
        div()
            .absolute()
            .left(px(self.left))
            .top(px(self.top))
            .child(rise(
                ElementId::Name(format!("share-picker-in:{request}").into()),
                picker,
                Rise::popover(OriginX::Left, false),
            ))
            .into_any_element()
    }
}

pub(super) fn title(c: &Chrome) -> AnyElement {
    let glyph = symbol(
        c.host.as_ref(),
        "rectangle.inset.filled.and.person.filled",
        13.0,
        panel::ICON_SLOT,
        SymbolWeight::Regular,
        c.p.icon,
    );
    header(glyph, "Share your screen", None, c.p)
}
