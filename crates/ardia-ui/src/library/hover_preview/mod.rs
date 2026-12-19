use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_engine::DownloadCommand;
use ardia_state::downloads::{Download, DownloadState};
use ardia_theme::layout::sidebar;
use ardia_theme::motion::{CubicBezier, LIBRARY_CURVE};
use ardia_theme::tokens::{radius, space};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::library::format::{NameFit, Tone, first_that_fits, fit_name, preview_line_choices};
use crate::library::model::{EntryCause, LibraryMsg, Section};
use crate::msg::Msg;
use crate::pages::downloads::{awaits_keep, file_exists};
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::{IconButton, TabControl, progress_bar};
use crate::primitives::icons::Icon;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{opacity, type_size};
use crate::scale::px;
use crate::window::chrome::Chrome;

mod card;

pub use card::*;

pub const COUNT: usize = 4;
pub const DELAY: Duration = Duration::from_millis(500);
pub const LEAVE_GRACE: Duration = Duration::from_millis(160);
pub const THUMB: f32 = 40.0;
pub const THUMB_RADIUS: f32 = 5.0;
pub const ROW: f32 = 56.0;
pub const GAP: f32 = 12.0;
pub const INSET: f32 = space::XXS;
pub const PAD: f32 = space::XS;
pub const LIFT: f32 = space::XS;
pub const LABEL_ALPHA: f32 = 0.85;
pub const NAME_HEAD_MIN: f32 = 32.0;
pub const FIT_SLACK: f32 = 2.0;
pub const PROGRESS_GAP: f32 = 3.0;
pub const FROM: f32 = 0.94;
pub const SHOW: Duration = Duration::from_millis(220);
pub const HIDE: Duration = Duration::from_millis(140);
pub const SHOW_CURVE: CubicBezier = LIBRARY_CURVE;
pub const HIDE_CURVE: CubicBezier = CubicBezier::EASE_OUT_CUBIC;
pub const BUTTON: f32 = 28.0;
pub const BUTTON_GLYPH: f32 = 16.0;
pub const CHAR_WIDTH: f32 = 0.55;
pub const FILE_DRAG_START: f32 = 4.0;

pub fn row_inset() -> f32 {
    sidebar::inset() - INSET
}

pub fn row_pad() -> f32 {
    sidebar::ROW_CONTENT_LEFT
}

pub fn card_radius() -> f32 {
    radius::card()
}

pub fn row_radius() -> f32 {
    radius::control()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hover {
    pub button: bool,
    pub inside: bool,
    pub show_at: Option<Instant>,
    pub hide_at: Option<Instant>,
    pub wanted: bool,
    pub turn: Option<Turn>,
    pub quiet: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub from: f32,
    pub on: bool,
    pub at: Instant,
    pub still: bool,
}

fn eased(curve: CubicBezier, start: Instant, now: Instant, length: Duration) -> f32 {
    let t = now.saturating_duration_since(start).as_secs_f32() / length.as_secs_f32();
    if t >= 1.0 {
        1.0
    } else {
        curve.ease(f64::from(t.max(0.0))) as f32
    }
}

impl Hover {
    fn clear(&mut self) {
        self.show_at = None;
        self.hide_at = None;
    }

    fn turn(&mut self, on: bool, now: Instant, still: bool) {
        if self.wanted == on {
            return;
        }
        let from = self.appear(now).0;
        self.wanted = on;
        self.turn = Some(Turn {
            from,
            on,
            at: now,
            still,
        });
    }

    pub fn enter_button(&mut self, now: Instant, blocked: bool) {
        if blocked {
            return;
        }
        match self.quiet {
            Some(true) => self.quiet = None,
            Some(false) => return,
            None => {}
        }
        self.button = true;
        self.clear();
        if self.wanted {
            return;
        }
        self.show_at = Some(now + DELAY);
    }

    pub fn leave_button(&mut self, now: Instant) {
        self.leave_button_with(now, false);
    }

    pub fn leave_button_with(&mut self, now: Instant, menu_open: bool) {
        if self.quiet.is_some() && !menu_open {
            self.quiet = Some(true);
        }
        self.button = false;
        self.settle(now);
    }

    pub fn enter_preview(&mut self) {
        self.inside = true;
        self.clear();
    }

    pub fn leave_preview(&mut self, now: Instant) {
        self.inside = false;
        self.settle(now);
    }

    fn settle(&mut self, now: Instant) {
        self.clear();
        if self.button || self.inside {
            return;
        }
        self.hide_at = Some(now + LEAVE_GRACE);
    }

    pub fn quiet_for_menu(&mut self) {
        self.clear();
        self.button = false;
        self.inside = false;
        self.quiet = Some(false);
        self.wanted = false;
        self.turn = None;
    }

    pub fn dismiss(&mut self, now: Instant, still: bool) {
        self.clear();
        self.button = false;
        self.inside = false;
        self.turn(false, now, still);
    }

    pub fn vanish(&mut self) {
        self.clear();
        self.button = false;
        self.inside = false;
        self.wanted = false;
        self.turn = None;
    }

    pub fn resolve(&mut self, now: Instant, still: bool) {
        if let Some(at) = self.show_at.filter(|at| *at <= now) {
            self.show_at = None;
            self.turn(true, at, still);
        }
        if let Some(at) = self.hide_at.filter(|at| *at <= now) {
            self.hide_at = None;
            self.turn(false, at, still);
        }
    }

    pub fn appear(&self, now: Instant) -> (f32, bool) {
        let Some(turn) = self.turn else {
            return (if self.wanted { 1.0 } else { 0.0 }, false);
        };
        let (length, curve, to) = if turn.on {
            (SHOW, SHOW_CURVE, 1.0)
        } else {
            (HIDE, HIDE_CURVE, 0.0)
        };
        let share = eased(curve, turn.at, now, length);
        (turn.from + (to - turn.from) * share, share < 1.0)
    }

    pub fn still(&self) -> bool {
        self.turn.is_some_and(|turn| turn.still)
    }

    pub fn next_wake(&self, now: Instant) -> Option<Duration> {
        [self.show_at, self.hide_at]
            .into_iter()
            .flatten()
            .map(|at| at.saturating_duration_since(now))
            .min()
    }

    pub fn idle(&self, now: Instant) -> bool {
        !self.wanted && self.show_at.is_none() && self.hide_at.is_none() && !self.appear(now).1
    }
}

thread_local! {
    static HOVERS: RefCell<HashMap<String, Hover>> = RefCell::new(HashMap::new());
}

pub fn forget_window(window: &str) {
    HOVERS.with(|cell| cell.borrow_mut().remove(window));
}

pub fn with_hover<R>(window: &str, f: impl FnOnce(&mut Hover) -> R) -> R {
    HOVERS.with(|cell| {
        let mut hovers = cell.borrow_mut();
        match hovers.get_mut(window) {
            Some(hover) => f(hover),
            None => {
                let mut hover = Hover::default();
                let out = f(&mut hover);
                if hover != Hover::default() {
                    hovers.insert(window.to_owned(), hover);
                }
                out
            }
        }
    })
}

pub fn hover_of(window: &str) -> Hover {
    HOVERS.with(|cell| cell.borrow().get(window).copied().unwrap_or_default())
}

pub fn blocked(c: &Chrome, has_downloads: bool) -> bool {
    crate::library::open(c.window.id.as_str())
        || popover_open(c)
        || crate::library::details::menu_open(c)
        || !has_downloads
        || !crate::sidebar::header::downloads_in_footer(c)
}

pub fn popover_open(c: &Chrome) -> bool {
    matches!(
        c.window.chrome.popover,
        Some(ardia_state::windows::Popover::Downloads)
    )
}

pub struct Stepped {
    pub hover: Hover,
    pub shown: bool,
    pub appear: f32,
    pub animating: bool,
    pub wake_in: Option<Duration>,
}

pub fn step(window: &str, blocked: bool, now: Instant, still: bool) -> Stepped {
    with_hover(window, |hover| {
        hover.resolve(now, still);
        if blocked && (hover.wanted || hover.show_at.is_some() || hover.hide_at.is_some()) {
            hover.dismiss(now, still);
        }
        let (appear, animating) = hover.appear(now);
        Stepped {
            hover: *hover,
            shown: hover.wanted && !blocked,
            appear,
            animating,
            wake_in: hover.next_wake(now),
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub left: f32,
    pub bottom: f32,
    pub width: f32,
    pub height: f32,
    pub anchor_x: f32,
}

pub fn placement(
    sidebar_width: f32,
    slot_left: f32,
    slot_size: f32,
    button: f32,
    rows: usize,
) -> Placement {
    let width = (sidebar_width - 2.0 * INSET).max(0.0);
    Placement {
        left: INSET - slot_left,
        bottom: (slot_size + button) / 2.0 + LIFT,
        width,
        height: PAD + rows as f32 * ROW,
        anchor_x: slot_left + button / 2.0 - INSET,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub opacity: f32,
    pub scale: f32,
    pub dx: f32,
    pub dy: f32,
}

pub fn motion_at(appear: f32, place: Placement, still: bool) -> Motion {
    if still {
        return Motion {
            opacity: appear,
            scale: 1.0,
            dx: 0.0,
            dy: 0.0,
        };
    }
    let lean = (1.0 - FROM) * (1.0 - appear);
    Motion {
        opacity: appear,
        scale: FROM + (1.0 - FROM) * appear,
        dx: (place.anchor_x - place.width / 2.0) * lean,
        dy: place.height / 2.0 * lean,
    }
}

fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * CHAR_WIDTH
}

pub fn fitted_name(filename: &str, siblings: &[&str], room: f32) -> NameFit {
    let size = type_size::body();
    fit_name(
        filename,
        siblings,
        room - FIT_SLACK,
        |text| text_width(text, size),
        NAME_HEAD_MIN,
    )
}

pub fn text_room(width: f32, blocked: bool) -> f32 {
    let buttons = if blocked { 2.0 * BUTTON } else { 0.0 };
    (width
        - 2.0 * row_inset()
        - 2.0 * row_pad()
        - THUMB
        - GAP
        - buttons
        - if blocked { GAP } else { 0.0 })
    .max(0.0)
}

fn redraw_after(window: &mut gpui::Window, cx: &mut gpui::App) {
    crate::window::panes::redraw_here().run(window, cx);
}

pub fn mark_left(window_key: &str) {
    with_hover(window_key, |hover| {
        if hover.quiet == Some(false) {
            hover.quiet = Some(true);
        }
    });
}

pub fn left_probe(c: &Chrome) -> Option<AnyElement> {
    let window_key = c.window.id.as_str().to_owned();
    (hover_of(&window_key).quiet == Some(false)).then(|| {
        crate::library::details::left_probe(c.ui.menu.is_some(), move || mark_left(&window_key))
    })
}

pub fn button_hover(
    window_key: String,
    blocked: bool,
    menu_shown: bool,
) -> impl Fn(&bool, &mut gpui::Window, &mut gpui::App) {
    move |hovered, window, cx| {
        let now = crate::sidebar::motion_clock::now();
        let menu_open = menu_shown || crate::window::hover_hold::native_menu_shown();
        with_hover(&window_key, |hover| {
            if *hovered {
                hover.enter_button(now, blocked);
            } else {
                hover.leave_button_with(now, menu_open);
            }
        });
        redraw_after(window, cx);
    }
}

pub fn quiet_now(window_key: &str) {
    with_hover(window_key, Hover::quiet_for_menu);
}

pub fn vanish_now(window_key: &str) {
    with_hover(window_key, Hover::vanish);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_preview_waits_half_a_second_and_a_short_hover_shows_nothing() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 499), false);
        assert!(!hover.wanted);
        assert_eq!(hover.next_wake(at(t0, 499)), Some(Duration::from_millis(1)));
        hover.resolve(at(t0, 500), false);
        assert!(hover.wanted);

        let mut brief = Hover::default();
        brief.enter_button(t0, false);
        brief.leave_button(at(t0, 300));
        brief.resolve(at(t0, 900), false);
        assert!(!brief.wanted);
        assert!(brief.idle(at(t0, 900)));
    }

    #[test]
    fn leaving_keeps_it_for_the_grace_and_moving_onto_it_keeps_it_open() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        hover.leave_button(at(t0, 1000));
        hover.resolve(at(t0, 1159), false);
        assert!(hover.wanted);
        hover.enter_preview();
        hover.resolve(at(t0, 2000), false);
        assert!(hover.wanted);
        hover.leave_preview(at(t0, 2000));
        hover.resolve(at(t0, 2160), false);
        assert!(!hover.wanted);
    }

    #[test]
    fn coming_back_to_the_button_within_the_grace_does_not_restart_the_delay() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        hover.leave_button(at(t0, 600));
        hover.enter_button(at(t0, 650), false);
        assert_eq!(hover.show_at, None);
        hover.resolve(at(t0, 2000), false);
        assert!(hover.wanted);
    }

    #[test]
    fn a_blocked_button_never_starts_the_timer_and_dismiss_closes_at_once() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, true);
        hover.resolve(at(t0, 900), false);
        assert!(!hover.wanted);
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        hover.dismiss(at(t0, 600), false);
        assert!(!hover.wanted && !hover.button && hover.show_at.is_none());
    }

    #[test]
    fn a_click_that_hands_over_to_the_library_takes_the_preview_away_in_the_same_frame() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        assert!(hover.appear(at(t0, 610)).0 > 0.0);
        hover.vanish();
        assert_eq!(hover.appear(at(t0, 610)), (0.0, false));
        assert!(hover.idle(at(t0, 610)));
        hover.resolve(at(t0, 2000), false);
        assert_eq!(hover.appear(at(t0, 2000)), (0.0, false));
    }

    #[test]
    fn it_shows_over_220_ms_and_hides_over_140_ms_from_wherever_it_was() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        assert_eq!(hover.appear(at(t0, 500)), (0.0, true));
        let half = hover.appear(at(t0, 610)).0;
        assert!(half > 0.5 && half < 1.0);
        assert_eq!(hover.appear(at(t0, 720)), (1.0, false));
        hover.dismiss(at(t0, 1000), false);
        assert!(hover.appear(at(t0, 1070)).0 > 0.0);
        assert_eq!(hover.appear(at(t0, 1140)), (0.0, false));

        let mut quick = Hover::default();
        quick.enter_button(t0, false);
        quick.resolve(at(t0, 500), false);
        let mid = quick.appear(at(t0, 550)).0;
        quick.dismiss(at(t0, 550), false);
        assert!((quick.appear(at(t0, 550)).0 - mid).abs() < 1e-6);
    }

    #[test]
    fn a_menu_hides_the_preview_at_once_and_it_waits_for_the_pointer_to_come_back() {
        let t0 = Instant::now();
        let mut hover = Hover::default();
        hover.enter_button(t0, false);
        hover.resolve(at(t0, 500), false);
        assert!(hover.wanted);
        hover.quiet_for_menu();
        assert_eq!(hover.appear(at(t0, 500)), (0.0, false));
        hover.enter_button(at(t0, 900), false);
        hover.resolve(at(t0, 2000), false);
        assert!(!hover.wanted, "still over the button after the menu");
        hover.leave_button(at(t0, 2100));
        hover.enter_button(at(t0, 2200), false);
        hover.resolve(at(t0, 2700), false);
        assert!(hover.wanted, "back after leaving and coming in again");
    }

    #[test]
    fn it_grows_from_the_button_and_reduce_motion_only_fades() {
        let place = placement(250.0, 10.0, 34.0, 34.0, 4);
        assert_eq!(place.width, 246.0);
        assert_eq!(place.left, -8.0);
        assert_eq!(place.bottom, 38.0);
        assert_eq!(place.height, 4.0 + 4.0 * 56.0);
        assert_eq!(place.anchor_x, 25.0);
        let start = motion_at(0.0, place, false);
        assert!((start.scale - 0.94).abs() < 1e-6);
        assert!((start.dx - (25.0 - 123.0) * 0.06).abs() < 1e-4);
        assert!((start.dy - 114.0 * 0.06).abs() < 1e-4);
        let rest = motion_at(1.0, place, false);
        assert_eq!(
            (rest.scale, rest.dx, rest.dy, rest.opacity),
            (1.0, 0.0, 0.0, 1.0)
        );
        let still = motion_at(0.3, place, true);
        assert_eq!((still.scale, still.dx, still.dy), (1.0, 0.0, 0.0));
        assert_eq!(still.opacity, 0.3);
    }

    #[test]
    fn similar_names_keep_their_telling_tail() {
        let names = [
            "Quarterly Report Final v1.pdf",
            "Quarterly Report Final v2.pdf",
        ];
        let fit = fitted_name(names[0], &names, 120.0);
        assert!(!fit.kept.is_empty());
        assert!(fit.kept.ends_with(".pdf"));
    }
}
