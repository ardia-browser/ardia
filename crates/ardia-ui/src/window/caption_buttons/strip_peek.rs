use super::*;

pub fn strip_peek_controls(
    platform: Platform,
    maximized: bool,
    frame: WindowFrame,
    corner_holds_captions: bool,
) -> Vec<Control> {
    let cornered = if corner_holds_captions {
        placement(platform, Spot::BareToolbar, maximized, frame).corner
    } else {
        Vec::new()
    };
    let strip = placement(platform, Spot::Strip, maximized, frame);
    let mut out: Vec<Control> = strip
        .spot
        .into_iter()
        .filter(|control| !cornered.contains(control) || *control == Control::Menu)
        .collect();
    for control in strip.corner {
        if !cornered.contains(&control) && !out.contains(&control) {
            out.push(control);
        }
    }
    out
}

pub fn strip_peek_window_controls(
    c: &Chrome,
    first: [f32; 2],
    platform: Platform,
    maximized: bool,
    frame: WindowFrame,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    draw_controls(
        c,
        first,
        strip_peek_controls(
            platform,
            maximized,
            frame,
            crate::window::caption_fit::corner_holds_captions(c, platform),
        ),
        spot_metrics(frame),
        [0.0, 0.0],
        window,
        cx,
    )
}
