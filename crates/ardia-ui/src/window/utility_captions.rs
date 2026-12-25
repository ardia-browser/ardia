use ardia_state::shortcuts::Platform;
use gpui::{AnyElement, Window};

use super::caption_buttons::{
    CaptionInk, CloseWith, Control, LIGHT_METRICS, Metrics, Sides, WindowFrame, caption_metrics_of,
    corner_first, inked_caption_button, lights, maximized_for_buttons, platform, traffic_light,
};
use crate::look::Palette;

pub fn sides(platform: Platform, maximized: bool, frame: WindowFrame) -> Sides {
    let sides = super::caption_buttons::sides(platform, maximized, frame);
    if platform == Platform::Linux && !lights(&sides.trailing) {
        return sides;
    }
    Sides {
        leading: sides.all(),
        trailing: Vec::new(),
    }
}

pub fn caption_buttons(
    first_light: [f32; 2],
    p: &Palette,
    window: &Window,
    close: CloseWith,
) -> Vec<AnyElement> {
    let platform = platform();
    placed(
        first_light,
        crate::scale::logical_size(window.viewport_size()).0,
        p,
        platform,
        maximized_for_buttons(platform, window),
        WindowFrame::of(window, window.is_fullscreen()),
        close,
    )
}

pub fn placed(
    first_light: [f32; 2],
    window_width: f32,
    p: &Palette,
    platform: Platform,
    maximized: bool,
    frame: WindowFrame,
    close: CloseWith,
) -> Vec<AnyElement> {
    let Sides { leading, trailing } = sides(platform, maximized, frame);
    let m = metrics(&leading, platform);
    let row = |first: [f32; 2], shown: Vec<Control>| {
        shown
            .into_iter()
            .enumerate()
            .map(move |(index, control)| (control, [first[0] + index as f32 * m.pitch, first[1]]))
    };
    let left = [first_light[0] - m.lead, first_light[1]];
    let right = corner_first([window_width, first_light[1]], trailing.len());
    row(left, leading)
        .chain(row(right, trailing))
        .map(|(control, center)| {
            let close = std::rc::Rc::clone(&close);
            if control.is_light() {
                traffic_light(control, center, p.dark, close)
            } else {
                inked_caption_button(control, center, CaptionInk::of_palette(p), m, close)
            }
        })
        .collect()
}

fn metrics(shown: &[Control], platform: Platform) -> Metrics {
    if lights(shown) {
        LIGHT_METRICS
    } else {
        caption_metrics_of(platform)
    }
}

pub fn row_right(first_light: [f32; 2], platform: Platform, frame: WindowFrame) -> f32 {
    let shown = sides(platform, false, frame).leading;
    if shown.is_empty() {
        return 0.0;
    }
    let m = metrics(&shown, platform);
    first_light[0] - m.lead + (shown.len() - 1) as f32 * m.pitch + m.button / 2.0
}

pub fn corner_room(platform: Platform, frame: WindowFrame) -> f32 {
    super::caption_buttons::corner_room(sides(platform, false, frame).trailing.len())
}
