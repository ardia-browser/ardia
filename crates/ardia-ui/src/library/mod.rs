pub mod cards;
pub mod days;
pub mod details;
pub mod downloads;
pub mod filter_pill;
pub mod folder;
pub mod footer_button;
pub mod format;
pub mod glyph;
pub mod history;
pub mod hover_preview;
pub mod icon_cache;
pub mod item_menu;
pub mod items;
pub mod keys;
pub mod layout;
pub mod media;
pub mod model;
pub mod motion;
pub mod panel;
pub mod profile_edit;
pub mod profiles;
pub mod rail;
pub mod search;
pub mod thumb_fit;
pub mod thumbs;
pub mod views;

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, prelude::*};

use crate::scale::px;
use crate::window::chrome::Chrome;

pub use layout::{MORPH_RESIZE, MorphResize, RAIL_WIDTH, panel_width};
pub use model::{
    EntryCause, ExitCause, ItemKey, LibraryFocus, LibraryMsg, LibraryUi, MediaKind, Morph,
    RoomFollow, Section, available, private, sections_for, swipe_reachable,
};

pub fn room_width(section: Section, profiles: usize, sidebar_w: f32, window_w: f32) -> f32 {
    layout::room_width(section, profiles, sidebar_w, window_w)
}

pub fn hide_for_quit() -> usize {
    crate::sidebar::pager::close_every_library()
}

pub fn open(window: &str) -> bool {
    crate::sidebar::pager::library_heading(window)
}

pub fn shows_files(window: &str) -> bool {
    open(window)
        && matches!(
            panel::shown_section(window),
            Some(Section::Media | Section::Downloads)
        )
}

pub fn lead(window: &str, now: std::time::Instant) -> f32 {
    crate::sidebar::pager::library_lead(window, now)
}

pub fn library_layer(c: &Chrome, ui: &LibraryUi, lead: f32) -> AnyElement {
    let private = private(c.state, c.window.id.as_str());
    let shown = ui.shown_section(private);
    div()
        .id("library")
        .debug_selector(|| "library".into())
        .size_full()
        .flex()
        .when(c.layout.trailing, |this| this.flex_row_reverse())
        .child(
            div()
                .id("library-rail")
                .debug_selector(|| "library-rail".into())
                .w(px(RAIL_WIDTH))
                .h_full()
                .flex_none()
                .child(rail::rail(c, shown, private)),
        )
        .child(
            div()
                .id(("library-panel", shown.order()))
                .debug_selector(|| "library-panel".into())
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(c.p.group_fill)
                .child(panel::panel(c, ui, shown, lead)),
        )
        .into_any_element()
}
