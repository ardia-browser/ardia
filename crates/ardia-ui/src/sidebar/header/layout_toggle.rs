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
        let icon = if c.window.kind != ardia_state::windows::WindowKind::LittleArdia
            && c.state.settings.sidebar_side == ardia_state::model::SidebarSide::Right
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

pub(super) struct HeaderBounds {
    pub sidebar_width: f32,
    pub centred: bool,
    pub overhang: f32,
    pub menu_room: f32,
    pub corner_room: f32,
    pub update_w: f32,
    pub downloads_here: bool,
    pub fallback_room: f32,
}

impl DiaLayoutToggle {
    pub(super) fn fit(
        c: &Chrome,
        raw_buttons_room: f32,
        profile_shown: bool,
        min_update_room: f32,
    ) -> Self {
        if c.layout.header <= ardia_theme::layout::sidebar::INSET + 1.0 {
            return Self {
                shown: false,
                room: 0.0,
            };
        }
        let available = (raw_buttons_room - min_update_room).max(0.0);
        let wants_profile = profile_shown && indicator_wanted(c);
        let name_min = 2.0 * crate::sidebar::header::INDICATOR_PAD
            + ardia_theme::layout::sidebar::PROFILE_NAME_MIN_TRUNCATED;
        let profile_min = if !wants_profile {
            0.0
        } else if available >= name_min {
            name_min + DOWNLOADS_GAP
        } else {
            INDICATOR_ICON_MIN_WIDTH + DOWNLOADS_GAP
        };
        let shown = shows_layout_toggle(c) && available >= TOOLS_PLATE + profile_min;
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

    pub(super) fn layout_bounds(self, b: HeaderBounds) -> ([f32; 2], f32) {
        if !b.centred {
            return (
                [
                    crate::sidebar::header::INDICATOR_X + b.overhang,
                    HEADER_RIGHT + b.corner_room,
                ],
                b.fallback_room,
            );
        }
        let trailing_w = crate::sidebar::header_room::trailing_width(b.update_w, b.downloads_here);
        let edges = if !self.shown {
            [
                crate::sidebar::header_room::centred_leading(b.update_w, b.downloads_here),
                HEADER_RIGHT + b.corner_room,
            ]
        } else {
            let trailing_pad = if b.corner_room <= 0.0 && b.menu_room <= 0.0 {
                HEADER_RIGHT + (TOOLS_PLATE - trailing_w).max(0.0)
            } else {
                HEADER_RIGHT + b.corner_room
            };
            [
                HEADER_RIGHT + (trailing_w - TOOLS_PLATE).max(0.0),
                trailing_pad,
            ]
        };
        let room = if !self.shown {
            b.fallback_room
        } else {
            let used = edges[0] + self.room + trailing_w + b.menu_room + edges[1];
            (b.sidebar_width - used).max(0.0).min(b.fallback_room)
        };
        (edges, room)
    }
}
