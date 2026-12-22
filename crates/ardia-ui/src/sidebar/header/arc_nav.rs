use super::*;

pub(super) struct ArcNav {
    pub(super) toggle: bool,
    pub(super) at: f32,
    pub(super) indicator_left: f32,
    pub(super) indicator_end: f32,
    pub(super) buttons: Vec<HeaderButton>,
    pub(super) step: f32,
    pub(super) plate: f32,
}

pub(super) fn arc_nav_layout(c: &Chrome, show_incognito: bool) -> ArcNav {
    let width = nav_width(c);
    let toggle = shows_arc_toggle(c);
    let dusk = caption_share(c.layout).is_some();
    let clear = dusk || arc_lights_hidden(c);
    let native = !clear && crate::window::caption_buttons::platform() == Platform::Mac;
    let at = if dusk {
        FULL_SCREEN_TOGGLE_X.min(nav_last_center(width) - TOOLS_BUTTON)
    } else {
        toggle_x(clear)
    };
    let indicator_left = match (dusk, toggle) {
        (true, true) => at + TOOLS_PITCH - TOOLS_PLATE / 2.0,
        (true, false) => TOOLS_EDGE,
        (false, _) => arc_incognito_left(toggle, at, native),
    };
    let indicator_end = width - if dusk { TOOLS_EDGE } else { HEADER_RIGHT };
    let (buttons, step, plate) = if show_incognito {
        nav_buttons_fitting_from(width, indicator_left + INDICATOR_ICON_WIDTH + 6.0)
    } else if native || dusk {
        let left = if toggle {
            at + TOOLS_PLATE / 2.0 + TOOLS_TOGGLE_GAP
        } else if native {
            mac_lights_end()
        } else {
            TOOLS_EDGE
        };
        nav_buttons_fitting_from(width, left)
    } else {
        let (buttons, step) = nav_buttons_fitting(width, toggle, clear);
        let first_from_toggle = (toggle && !buttons.is_empty())
            .then(|| nav_last_center(width) - (buttons.len() - 1) as f32 * step - at);
        let plate = nav_plate(step, first_from_toggle);
        (buttons, step, plate)
    };
    ArcNav {
        toggle,
        at,
        indicator_left,
        indicator_end,
        plate,
        buttons,
        step,
    }
}
