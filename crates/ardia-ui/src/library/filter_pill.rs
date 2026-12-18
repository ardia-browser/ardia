use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use ardia_theme::motion::Spring;
use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};

use crate::library::model::{LibraryMsg, LibraryUi, MediaKind};
use crate::library::panel::Effects;
use crate::msg::Msg;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::tokens::{SpringPair, type_size};
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;

pub const HEIGHT: f32 = 26.0;
pub const INSET: f32 = 2.0;
pub const BORDER: f32 = 0.5;
pub const RADIUS: f32 = 10.0;

pub fn pill_radius() -> f32 {
    (RADIUS - INSET).max(0.0)
}
pub const CHOICES: [Option<MediaKind>; 4] = [
    None,
    Some(MediaKind::Image),
    Some(MediaKind::Video),
    Some(MediaKind::Audio),
];

pub fn title(choice: Option<MediaKind>) -> &'static str {
    match choice {
        None => "All",
        Some(MediaKind::Image) => "Images",
        Some(MediaKind::Video) => "Videos",
        Some(MediaKind::Audio) => "Audio",
    }
}

pub fn order(choice: Option<MediaKind>) -> usize {
    CHOICES
        .iter()
        .position(|candidate| *candidate == choice)
        .unwrap_or(0)
}

pub fn lit(position: f32, index: usize) -> f32 {
    (1.0 - (position - index as f32).abs()).clamp(0.0, 1.0)
}

pub fn segment_width(width: f32) -> f32 {
    ((width - 2.0 * INSET) / CHOICES.len() as f32).max(0.0)
}

#[derive(Clone, Copy, Debug)]
struct Pill {
    spring: SpringPair,
    target: usize,
}

thread_local! {
    static PILLS: RefCell<HashMap<String, Pill>> = RefCell::new(HashMap::new());
}

pub fn position(window: &str, target: usize, now: Instant, still: bool) -> (f32, bool) {
    PILLS.with(|cell| {
        let mut pills = cell.borrow_mut();
        let fresh = || Pill {
            spring: SpringPair::at((target as f32, 0.0)),
            target,
        };
        crate::primitives::keyed::with_slot_or(&mut pills, window, fresh, |pill| {
            if pill.target != target {
                pill.target = target;
                if still {
                    pill.spring.jump((target as f32, 0.0));
                } else {
                    pill.spring
                        .retarget((target as f32, 0.0), now, Spring::LIBRARY_FILTER);
                }
            }
            if still {
                pill.spring.jump((target as f32, 0.0));
            }
            let (at, _) = pill.spring.value(now);
            (at, pill.spring.running(now))
        })
    })
}

fn press(window: &str, index: usize) {
    let now = motion_clock::now();
    let still = motion_clock::still();
    position(window, index, now, still);
}

pub fn forget_window(window: &str) {
    PILLS.with(|cell| cell.borrow_mut().remove(window));
}

pub fn filter_pill(c: &Chrome, ui: &LibraryUi, width: f32) -> AnyElement {
    let p = *c.p;
    let window = c.window.id.as_str();
    let chosen = order(ui.filter);
    let now = motion_clock::now();
    let target = PILLS.with(|cell| {
        cell.borrow()
            .get(window)
            .filter(|pill| pill.spring.running(now))
            .map_or(chosen, |pill| pill.target)
    });
    let (at, running) = position(window, target, now, motion_clock::still());
    let segment = segment_width(width);
    let mut row = div()
        .id("library-filter")
        .debug_selector(|| "library-filter".into())
        .a11y(Role::RadioGroup, "Media Type")
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(HEIGHT))
        .rounded(px(RADIUS))
        .bg(p.pinned_resting)
        .border(px(BORDER))
        .border_color(p.pinned_resting_stroke)
        .child(
            div()
                .absolute()
                .top(px(INSET - BORDER))
                .left(px(INSET - BORDER + at * segment))
                .w(px(segment))
                .h(px(HEIGHT - 2.0 * INSET))
                .rounded(px(pill_radius()))
                .bg(p.tab_selected),
        )
        .child(Effects::new(c.emit, Vec::new(), running));
    for (index, choice) in CHOICES.iter().copied().enumerate() {
        let shine = lit(at, index);
        let name = title(choice);
        let emit = c.emit.clone();
        let pressed_window = window.to_owned();
        let label = |weight: FontWeight, color: gpui::Hsla, alpha: f32| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(type_size::small()))
                .font_weight(weight)
                .text_color(color)
                .opacity(alpha)
                .child(SharedString::new_static(name))
        };
        row = row.child(
            div()
                .id(("library-filter-choice", index))
                .debug_selector(move || format!("library-filter-{}", name.to_lowercase()))
                .a11y(Role::RadioButton, name)
                .a11y_toggled(index == chosen)
                .absolute()
                .top(px(INSET - BORDER))
                .left(px(INSET - BORDER + index as f32 * segment))
                .w(px(segment))
                .h(px(HEIGHT - 2.0 * INSET))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    press(&pressed_window, index);
                    emit.defer(Msg::Library(LibraryMsg::Filter(choice)), window, cx);
                })
                .child(label(FontWeight::MEDIUM, p.text_secondary, 1.0 - shine))
                .child(label(FontWeight::SEMIBOLD, p.text, shine)),
        );
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn segments_read_all_images_videos_audio() {
        let titles: Vec<&str> = CHOICES.iter().map(|choice| title(*choice)).collect();
        assert_eq!(titles, ["All", "Images", "Videos", "Audio"]);
        assert_eq!(order(Some(MediaKind::Video)), 2);
    }

    #[test]
    fn labels_crossfade_by_distance_from_the_pill() {
        assert_eq!(lit(1.0, 1), 1.0);
        assert_eq!(lit(1.5, 1), 0.5);
        assert_eq!(lit(1.5, 2), 0.5);
        assert_eq!(lit(3.0, 0), 0.0);
    }

    #[test]
    fn the_pill_springs_to_a_new_segment_and_settles_there() {
        let start = Instant::now();
        let (at, running) = position("pill-spring", 0, start, false);
        assert_eq!((at, running), (0.0, false));
        let (moving, running) =
            position("pill-spring", 3, start + Duration::from_millis(40), false);
        assert!(running);
        assert!(moving < 3.0);
        let (later, _) = position("pill-spring", 3, start + Duration::from_millis(120), false);
        assert!(later > moving && later <= 3.05);
        let (rest, running) = position("pill-spring", 3, start + Duration::from_secs(2), false);
        assert_eq!((rest, running), (3.0, false));
        forget_window("pill-spring");
    }

    #[test]
    fn reduce_motion_jumps_the_pill() {
        let start = Instant::now();
        position("pill-still", 0, start, true);
        let (at, running) = position("pill-still", 2, start, true);
        assert_eq!((at, running), (2.0, false));
        forget_window("pill-still");
    }

    #[test]
    fn the_track_and_pill_corners_are_concentric() {
        assert_eq!(RADIUS, 10.0);
        assert_eq!(pill_radius(), 8.0);
    }

    #[test]
    fn segments_share_the_width_inside_the_inset() {
        assert_eq!(segment_width(248.0), 61.0);
        assert_eq!(segment_width(0.0), 0.0);
    }
}
