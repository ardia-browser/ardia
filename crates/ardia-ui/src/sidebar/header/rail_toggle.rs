use super::{
    DOWNLOADS_GAP, DOWNLOADS_SIZE, TOOLS_GLYPH, TOOLS_PLATE, header_actions_crowded,
    shows_arc_toggle,
};
use crate::msg::Msg;
use crate::primitives::controls::IconButton;
use crate::scale::px;
use crate::window::chrome::Chrome;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};

pub fn downloads_in_footer(c: &Chrome) -> bool {
    !c.layout.top_bar() && (c.layout.sidebar_shows_address() || header_actions_crowded(c))
}

pub(super) fn beside_lights(c: &Chrome) -> (Option<AnyElement>, f32) {
    if toggle_beside_lights(c) {
        (Some(header_toggle(c)), TOOLS_PLATE + DOWNLOADS_GAP)
    } else {
        (None, 0.0)
    }
}

pub fn toggle_in_toolbar(c: &Chrome) -> bool {
    c.state.settings.show_sidebar_button
        && (c.layout.top_bar()
            || (!c.state.sidebar_rail_shown(c.window.id.as_str()) && !toggle_beside_lights(c)))
}

pub fn toggle_beside_lights(c: &Chrome) -> bool {
    c.state.collapses_to_rail(c.window.id.as_str())
        && shows_arc_toggle(c)
        && !c.layout.sidebar_shows_address()
        && !c.layout.window_frame.full_screen
        && !c.layout.lights_in_toolbar()
}

fn header_toggle(c: &Chrome) -> AnyElement {
    let shown = c.layout.sidebar.is_some() && c.layout.peek.is_none();
    let tip = crate::content::find_bar::with_shortcut(
        if shown { "Hide Tabs" } else { "Show Tabs" },
        crate::keybindings::hint(c.state, "toggleSidebar"),
    );
    div()
        .flex_none()
        .ml(px(DOWNLOADS_GAP))
        .h(px(DOWNLOADS_SIZE))
        .flex()
        .items_center()
        .child(
            IconButton::new(
                "sidebar-header-toggle",
                crate::content::toolbar::tabs_toggle_icon(c.state, c.window.id.as_str()),
                c.p,
            )
            .square(TOOLS_PLATE, ardia_theme::tokens::radius::toolbar())
            .glyph(TOOLS_GLYPH)
            .fills(c.p.tab_hover, c.p.tab_pressed)
            .observed_control(crate::press_telemetry::dead_click::SIDEBAR_TOGGLE)
            .tooltip(tip, c.p)
            .on_click(c.emit.click(Msg::command("toggleSidebar"))),
        )
        .into_any_element()
}
