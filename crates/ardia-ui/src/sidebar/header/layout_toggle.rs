use ardia_theme::tokens::space;
use gpui::{AnyElement, IntoElement, MouseButton, ParentElement, Styled, div, prelude::*};

use crate::content::find_bar::with_shortcut;
use crate::keybindings::hint;
use crate::msg::Msg;
use crate::primitives::controls::IconButton;
use crate::primitives::icons::Icon;
use crate::scale::px;
use crate::sidebar::header::{
    DOWNLOADS_GAP, HEADER_RIGHT, INDICATOR_ICON_MIN_WIDTH, TOOLS_PLATE, indicator_wanted,
    minimal_parts_hidden, window_menu,
};
use crate::window::chrome::Chrome;

pub fn shows_layout_toggle(c: &Chrome) -> bool {
    !minimal_parts_hidden(c) && !ardia_theme::theme_look::hides("tabLayoutButton")
}

pub fn layout_toggle_button(c: &Chrome, in_strip: bool) -> AnyElement {
    let (id, glyph, title) = if in_strip {
        let icon = if c.state.sidebar_side(c.window.id.as_str())
            == ardia_state::model::SidebarSide::Right
        {
            Icon::SidebarRight
        } else {
            Icon::SidebarLeft
        };
        ("strip-layout-toggle", icon, "Move Tabs to Sidebar")
    } else {
        ("sidebar-layout-toggle", Icon::TopStrip, "Move Tabs to Top")
    };
    IconButton::new(id, glyph, c.p)
        .size(ardia_theme::tokens::icon_button::TOOLBAR)
        .shrinks_on_press()
        .selector("tab-layout-toggle")
        .tooltip(with_shortcut(title, hint(c.state, "toggleTabLayout")), c.p)
        .on_click(c.emit.click(Msg::command("toggleTabLayout")))
        .into_any_element()
}

pub(super) struct ArcLayoutSlot {
    pub toggle: bool,
    pub at: f32,
    pub y: f32,
    pub nav_right: f32,
    pub first_nav_left: Option<f32>,
    pub show_incognito: bool,
}

pub(super) fn arc_layout_toggle(c: &Chrome, slot: ArcLayoutSlot) -> Option<AnyElement> {
    if !shows_layout_toggle(c) || slot.show_incognito {
        return None;
    }
    let layout_at = if slot.toggle {
        slot.at + TOOLS_PLATE + space::XXS
    } else {
        slot.at
    };
    let first_nav_left = slot.first_nav_left.unwrap_or(slot.nav_right - HEADER_RIGHT);
    if layout_at + TOOLS_PLATE / 2.0 + space::XXS > first_nav_left {
        return None;
    }
    Some(
        div()
            .when(c.layout.peek.is_none(), |this| {
                this.on_mouse_down(MouseButton::Right, window_menu::control_press)
            })
            .absolute()
            .left(px(layout_at - TOOLS_PLATE / 2.0))
            .top(px(slot.y - TOOLS_PLATE / 2.0))
            .child(layout_toggle_button(c, false))
            .into_any_element(),
    )
}

#[derive(Clone, Copy)]
pub(super) struct DiaLayoutToggle {
    pub shown: bool,
    pub room: f32,
}

impl DiaLayoutToggle {
    pub(super) fn fit(c: &Chrome, raw_buttons_room: f32, profile_shown: bool) -> Self {
        if c.layout.header <= ardia_theme::layout::sidebar::INSET + 1.0 {
            return Self {
                shown: false,
                room: 0.0,
            };
        }
        let wants_profile = profile_shown && indicator_wanted(c);
        let name_min = 2.0 * crate::sidebar::header::INDICATOR_PAD
            + ardia_theme::layout::sidebar::PROFILE_NAME_MIN_TRUNCATED;
        let profile_min = if !wants_profile {
            0.0
        } else if raw_buttons_room >= name_min {
            name_min + DOWNLOADS_GAP
        } else {
            INDICATOR_ICON_MIN_WIDTH + DOWNLOADS_GAP
        };
        let shown = shows_layout_toggle(c) && raw_buttons_room >= TOOLS_PLATE + profile_min;
        let room = if shown {
            TOOLS_PLATE + if wants_profile { DOWNLOADS_GAP } else { 0.0 }
        } else {
            0.0
        };
        Self { shown, room }
    }

    pub(super) fn element(
        self,
        c: &Chrome,
        centred: bool,
        profile_shown: bool,
    ) -> Option<AnyElement> {
        self.shown.then(|| {
            div()
                .when(c.layout.peek.is_none(), |this| {
                    this.on_mouse_down(MouseButton::Right, window_menu::control_press)
                })
                .flex_none()
                .when(!centred && profile_shown && indicator_wanted(c), |this| {
                    this.mr(px(DOWNLOADS_GAP))
                })
                .child(layout_toggle_button(c, false))
                .into_any_element()
        })
    }

    pub(super) fn centred_edges(
        self,
        trailing_w: f32,
        menu_room: f32,
        corner_room: f32,
        fallback_leading: f32,
    ) -> [f32; 2] {
        if !self.shown {
            return [fallback_leading, HEADER_RIGHT + corner_room];
        }
        let trailing_pad = if corner_room <= 0.0 && menu_room <= 0.0 {
            HEADER_RIGHT + (TOOLS_PLATE - trailing_w).max(0.0)
        } else {
            HEADER_RIGHT + corner_room
        };
        let leading = HEADER_RIGHT + (trailing_w - TOOLS_PLATE).max(0.0);
        [leading, trailing_pad]
    }
}
