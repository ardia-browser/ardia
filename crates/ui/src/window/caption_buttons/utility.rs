use gpui::{AnyElement, Window};
use state::shortcuts::Platform;

use super::{
    CaptionInk, CloseWith, Control, LIGHT_METRICS, Metrics, WindowFrame, caption_metrics_of,
    captions, inked_caption_button, lights, platform, removes_the_window, traffic_light,
};
use crate::look::Palette;

pub fn caption_buttons(
    first_light: [f32; 2],
    p: &Palette,
    platform: Platform,
    maximized: bool,
    frame: WindowFrame,
    close: CloseWith,
) -> Vec<AnyElement> {
    utility_buttons(
        first_light,
        p,
        platform,
        captions(platform, maximized, frame),
        close,
    )
}

pub(crate) fn scrolling_window_buttons(window: &Window, p: &Palette) -> Vec<AnyElement> {
    let platform = platform();
    if platform != Platform::Linux {
        return Vec::new();
    }
    let mut shown = captions(
        platform,
        super::maximized_for_buttons(platform, window),
        WindowFrame::of(window, window.is_fullscreen()),
    );
    if !window.is_resizable() {
        shown.retain(|control| {
            !matches!(
                control,
                Control::Maximize | Control::Restore | Control::ZoomLight
            )
        });
    }
    utility_buttons(
        theme::layout::lights::SETTINGS_CENTER,
        p,
        platform,
        shown,
        removes_the_window(),
    )
}

fn utility_buttons(
    first_light: [f32; 2],
    p: &Palette,
    platform: Platform,
    shown: Vec<Control>,
    close: CloseWith,
) -> Vec<AnyElement> {
    let m = utility_metrics(&shown, platform);
    shown
        .into_iter()
        .enumerate()
        .map(|(index, control)| {
            let center = [
                first_light[0] - m.lead + index as f32 * m.pitch,
                first_light[1],
            ];
            let close = std::rc::Rc::clone(&close);
            if control.is_light() {
                traffic_light(control, center, p.dark, close)
            } else {
                inked_caption_button(control, center, CaptionInk::of_palette(p), m, close)
            }
        })
        .collect()
}

fn utility_metrics(shown: &[Control], platform: Platform) -> Metrics {
    if lights(shown) {
        LIGHT_METRICS
    } else {
        caption_metrics_of(platform)
    }
}

pub fn utility_row_right(first_light: [f32; 2], platform: Platform, frame: WindowFrame) -> f32 {
    let shown = captions(platform, false, frame);
    if shown.is_empty() {
        return 0.0;
    }
    let m = utility_metrics(&shown, platform);
    first_light[0] - m.lead + (shown.len() - 1) as f32 * m.pitch + m.button / 2.0
}
