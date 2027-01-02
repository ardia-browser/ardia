use state::model::EffectiveLayout;
use state::shortcuts::Platform;
use theme::layout::{lights, sidebar};

use super::{
    DOWNLOADS_GAP, DOWNLOADS_SIZE, HEADER_RIGHT, INDICATOR_ICON_MIN_WIDTH, INDICATOR_X,
    header_menu_room, indicator_wanted, mac_indicator_overhang, menu_in_caption_row,
    reserve_downloads_space,
};
use crate::content::toolbar::{IncognitoCuePlacement, incognito_cue_placement};
use crate::sidebar::header_room::{corner_claim, corner_over_peek};
use crate::window::caption_buttons::{
    LIGHT, LIGHT_PITCH, MOST_CONTROLS, Metrics, Spot, WindowFrame, leading_overhang_with, platform,
    spot_metrics, strip_slot_empty,
};
use crate::window::chrome::Chrome;

pub(super) fn header_actions_crowded(c: &Chrome) -> bool {
    let overhang = leading_overhang(c);
    let corner = corner_claim(c);
    if overhang.max(corner) <= 0.0 || c.layout.strip.is_some() {
        return false;
    }
    let indicator = if indicator_beside_windows_buttons(c) {
        INDICATOR_ICON_MIN_WIDTH + DOWNLOADS_GAP
    } else {
        0.0
    };
    let update = crate::sidebar::update_button::width(c, crate::sidebar::update_button::Fit::Icon);
    let downloads = if reserve_downloads_space(c) {
        DOWNLOADS_SIZE
    } else {
        0.0
    };
    let gap = if update > 0.0 && downloads > 0.0 {
        crate::sidebar::update_button::GAP
    } else {
        0.0
    };
    INDICATOR_X
        + overhang
        + indicator
        + update
        + gap
        + downloads
        + header_menu_room(c)
        + HEADER_RIGHT
        + corner
        > c.layout.sidebar_width + 0.01
}

fn indicator_beside_windows_buttons(c: &Chrome) -> bool {
    if platform() != Platform::Windows || c.layout.layout == EffectiveLayout::TopStrip {
        return false;
    }
    if c.layout.sidebar_shows_address() {
        incognito_cue_placement(c) == IncognitoCuePlacement::SidebarHeader
            && !menu_in_caption_row(c)
    } else {
        !theme::theme_look::hides("profile") && indicator_wanted(c)
    }
}

pub(crate) fn window_button_metrics(c: &Chrome, frame: WindowFrame) -> Metrics {
    let m = spot_metrics(frame);
    if !indicator_beside_windows_buttons(c) {
        return m;
    }
    let left = lights::X - m.lead - m.button / 2.0;
    let gap = INDICATOR_X - lights::X - 2.0 * LIGHT_PITCH - LIGHT / 2.0;
    let right = c.layout.sidebar_width - HEADER_RIGHT - INDICATOR_ICON_MIN_WIDTH - gap;
    m.fitted(MOST_CONTROLS, right - left)
}

pub(super) fn leading_overhang(c: &Chrome) -> f32 {
    if platform() == Platform::Mac {
        if c.layout.trailing {
            return 0.0;
        }
        return mac_indicator_overhang();
    }
    if corner_over_peek(c.layout).is_some()
        && strip_slot_empty(Platform::Linux, c.layout.window_frame)
    {
        return sidebar::INSET - INDICATOR_X;
    }
    leading_overhang_with(
        platform(),
        Spot::ToolbarSidebar,
        c.layout.window_frame,
        window_button_metrics(c, c.layout.window_frame),
    )
}

pub(super) fn incognito_overhang(c: &Chrome, toggle: bool) -> f32 {
    if indicator_beside_windows_buttons(c) && !toggle {
        leading_overhang(c)
    } else {
        0.0
    }
}

pub(super) fn centred_name_room(c: &Chrome) -> f32 {
    if platform() != Platform::Windows {
        return f32::INFINITY;
    }
    let m = window_button_metrics(c, c.layout.window_frame);
    let menu_right = lights::X - m.lead + m.button / 2.0;
    c.layout.sidebar_width - 2.0 * (menu_right + DOWNLOADS_GAP)
}
