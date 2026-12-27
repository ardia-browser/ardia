use ardia_state::model::EffectiveLayout;
use ardia_state::shortcuts::Platform;
use ardia_theme::layout::lights;
use ardia_theme::tokens::{icon_button, space};
use gpui::{AnyElement, ParentElement, Styled, div, prelude::*};

use super::{
    CaptionInk, CloseWith, Control, LINUX_METRICS, Metrics, Spot, WindowFrame,
    inked_caption_button, placed_sized, platform, sides,
};
use crate::look::Palette;
use crate::scale::px;
use crate::sidebar::header::{TOOLS_EDGE, TOOLS_PITCH, TOOLS_PLATE};
use crate::window::layout::ChromeLayout;

pub const METRICS: Metrics = Metrics {
    button: icon_button::M.box_size,
    height: icon_button::M.box_size,
    pitch: 37.0,
    lead: 0.0,
    glyph: 12.0,
    radius: icon_button::M.box_size / 2.0,
};

const MENU_X: f32 = lights::ARC_CENTER[0] - LINUX_METRICS.lead;
const TOGGLE_X: f32 = MENU_X + TOOLS_PITCH;

fn count(frame: WindowFrame) -> usize {
    if platform() != Platform::Linux {
        return 0;
    }
    let sides = sides(Platform::Linux, false, frame);
    if sides.leading.is_empty() && !super::lights(&sides.trailing) {
        sides.trailing.len()
    } else {
        0
    }
}

fn buttons_width(count: usize) -> f32 {
    METRICS.button + count.saturating_sub(1) as f32 * METRICS.pitch + space::S
}

pub fn width_needed(count: usize) -> f32 {
    let toggle_right = TOGGLE_X + TOOLS_PLATE / 2.0;
    let navigation = TOOLS_PLATE + 2.0 * TOOLS_PITCH;
    toggle_right + space::XS + navigation + buttons_width(count) + TOOLS_EDGE
}

pub fn fits(sidebar_width: f32, frame: WindowFrame) -> bool {
    let count = count(frame);
    count > 0 && sidebar_width >= width_needed(count)
}

fn shown(layout: &ChromeLayout) -> bool {
    layout.layout == EffectiveLayout::ArcSidebar
        && Spot::arc(
            layout.trailing,
            layout.sidebar_field,
            layout.sidebar_width,
            layout.window_frame,
        ) == Spot::RightArcRow
}

pub fn room(layout: &ChromeLayout) -> f32 {
    if shown(layout) {
        buttons_width(count(layout.window_frame))
    } else {
        0.0
    }
}

pub fn toggle_x(layout: &ChromeLayout) -> Option<f32> {
    shown(layout).then_some(TOGGLE_X)
}

pub fn navigation_left(layout: &ChromeLayout, toggle: bool) -> Option<f32> {
    let last = if toggle { TOGGLE_X } else { MENU_X };
    shown(layout).then_some(last + TOOLS_PLATE / 2.0 + space::XS)
}

pub(super) fn button(
    control: Control,
    center: [f32; 2],
    p: &Palette,
    close_with: CloseWith,
) -> AnyElement {
    let circle = placed_sized("caption-circle", center, METRICS.button, METRICS.height)
        .size(px(METRICS.button))
        .rounded(px(METRICS.radius))
        .bg(p.toolbar_hover);
    let ink = CaptionInk::of_palette(p);
    div()
        .absolute()
        .left_0()
        .top_0()
        .child(circle)
        .child(inked_caption_button(
            control, center, ink, METRICS, close_with,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::{draw_as, lay_out_as, set_style, style};
    use super::*;
    use ardia_state::settings::WindowButtons;
    use gpui::{WindowButton as B, WindowButtonLayout};

    struct Pinned(WindowButtons);

    impl Drop for Pinned {
        fn drop(&mut self) {
            draw_as(None);
            set_style(self.0);
            lay_out_as(None);
        }
    }

    #[test]
    fn only_linux_native_buttons_on_the_right_share_the_row() {
        let _pinned = Pinned(style());
        let lay_out = |left, right| lay_out_as(Some(Some(WindowButtonLayout { left, right })));
        let all = [Some(B::Minimize), Some(B::Maximize), Some(B::Close)];
        let none = [None; 3];
        let own = WindowFrame::OWN;
        draw_as(Some(Platform::Linux));
        set_style(WindowButtons::Native);
        lay_out(none, all);
        assert_eq!(width_needed(3), 292.0);
        assert!(fits(292.0, own) && !fits(291.0, own));
        assert!(!fits(400.0, WindowFrame::own(true)), "full screen");
        for (left, right) in [
            (all, none),
            ([Some(B::Close), None, None], all),
            (none, none),
        ] {
            lay_out(left, right);
            assert!(!fits(400.0, own), "{left:?}:{right:?}");
        }
        lay_out(none, all);
        for other in [WindowButtons::TrafficLights, WindowButtons::Hidden] {
            set_style(other);
            assert!(!fits(400.0, own), "{other:?}");
        }
        set_style(WindowButtons::Native);
        for other in [Platform::Windows, Platform::Mac] {
            draw_as(Some(other));
            assert!(!fits(400.0, own), "{other:?}");
        }
    }
}
