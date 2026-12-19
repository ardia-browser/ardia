use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_state::downloads::DownloadState;
use gpui::{
    AnyElement, App, IntoElement, MouseButton, ParentElement, RenderOnce, Styled, Window, div,
    prelude::*,
};

use crate::content::find_bar::with_shortcut;
use crate::keybindings::hint;
use crate::library::glyph::{self, Family, Mark, Shown};
use crate::library::hover_preview;
use crate::library::model::{EntryCause, LibraryMsg};
use crate::library::motion::{self, FINISHED_HOLD, Lid, SWAP_OUT, Swap};
use crate::library::panel::Effects;
use crate::msg::{MenuTarget, Msg};
use crate::pages::downloads::{awaits_keep, shown_downloads};
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::{TabControl, tooltip};
use crate::scale::px;
use crate::sidebar::header::DOWNLOADS_RADIUS;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;

pub const GLYPH: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Resting,
    Downloading,
    Blocked,
}

pub fn button_state(blocked: bool, downloading: bool) -> ButtonState {
    if blocked {
        ButtonState::Blocked
    } else if downloading {
        ButtonState::Downloading
    } else {
        ButtonState::Resting
    }
}

pub fn label(state: ButtonState) -> &'static str {
    match state {
        ButtonState::Resting => "Library",
        ButtonState::Downloading => "Library, downloading",
        ButtonState::Blocked => "Library, download needs review",
    }
}

pub fn shown_here(c: &Chrome) -> bool {
    crate::library::available(c.state, c.window.id.as_str()) && c.layout.strip.is_none()
}

pub fn button_size() -> f32 {
    crate::sidebar::footer::footer_slot().size
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterGlyph {
    Idle,
    Open,
    Downloading,
    Finished,
    Blocked,
}

impl FooterGlyph {
    pub fn boxed(self) -> bool {
        matches!(self, FooterGlyph::Idle | FooterGlyph::Open)
    }

    pub fn mark(self) -> Mark {
        match self {
            FooterGlyph::Idle | FooterGlyph::Open => glyph::ARCHIVE,
            FooterGlyph::Downloading => glyph::DOWNLOADS,
            FooterGlyph::Finished => glyph::FINISHED,
            FooterGlyph::Blocked => glyph::BLOCKED,
        }
    }
}

pub fn footer_glyph(open: bool, state: ButtonState, just_finished: bool) -> FooterGlyph {
    match (open, state, just_finished) {
        (true, _, _) => FooterGlyph::Open,
        (false, ButtonState::Blocked, _) => FooterGlyph::Blocked,
        (false, ButtonState::Downloading, _) => FooterGlyph::Downloading,
        (false, ButtonState::Resting, true) => FooterGlyph::Finished,
        (false, ButtonState::Resting, false) => FooterGlyph::Idle,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footer {
    pub glyph: FooterGlyph,
    pub status: FooterGlyph,
    pub replaced: Option<(FooterGlyph, Instant)>,
    pub boxed: Swap,
    pub shown_status: Swap,
    pub lid: Lid,
    pub was_downloading: bool,
    pub finished_at: Option<Instant>,
}

impl Footer {
    fn new(glyph: FooterGlyph) -> Footer {
        Footer {
            glyph,
            status: if glyph.boxed() {
                FooterGlyph::Downloading
            } else {
                glyph
            },
            replaced: None,
            boxed: Swap::new(glyph.boxed()),
            shown_status: Swap::new(!glyph.boxed()),
            lid: Lid::new(glyph == FooterGlyph::Open),
            was_downloading: false,
            finished_at: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub open: bool,
    pub state: ButtonState,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stepped {
    pub footer: Footer,
    pub wake_in: Option<Duration>,
}

pub fn step(footer: Option<Footer>, seen: Seen, now: Instant, still: bool) -> Stepped {
    let downloading = seen.state == ButtonState::Downloading;
    let mut footer = footer.unwrap_or_else(|| {
        let mut fresh = Footer::new(footer_glyph(seen.open, seen.state, false));
        fresh.was_downloading = downloading;
        fresh
    });
    let mut wake_in = None;
    if footer.was_downloading && seen.state == ButtonState::Resting && seen.finished {
        footer.finished_at = Some(now);
        wake_in = Some(FINISHED_HOLD);
    }
    if seen.state != ButtonState::Resting {
        footer.finished_at = None;
    }
    footer.was_downloading = downloading;
    let just_finished = footer
        .finished_at
        .is_some_and(|at| now.saturating_duration_since(at) < FINISHED_HOLD);
    if !just_finished {
        footer.finished_at = None;
    }
    let glyph = footer_glyph(seen.open, seen.state, just_finished);
    if glyph != footer.glyph {
        if !glyph.boxed() && !footer.glyph.boxed() && glyph != footer.status {
            footer.replaced = (!still).then_some((footer.status, now));
        }
        if !glyph.boxed() {
            footer.status = glyph;
        }
        footer.boxed.set(glyph.boxed(), now, still);
        footer.shown_status.set(!glyph.boxed(), now, still);
        footer.lid.set(glyph == FooterGlyph::Open, now, still);
        footer.glyph = glyph;
    }
    if let Some((_, at)) = footer.replaced
        && now.saturating_duration_since(at) >= SWAP_OUT.max(Duration::from_millis(600))
    {
        footer.replaced = None;
    }
    Stepped { footer, wake_in }
}

thread_local! {
    static FOOTERS: RefCell<HashMap<String, Footer>> = RefCell::new(HashMap::new());
}

pub fn forget_window(window: &str) {
    hover_preview::forget_window(window);
    FOOTERS.with(|cell| cell.borrow_mut().remove(window));
}

fn prune_footers(state: &ardia_state::BrowserState) {
    FOOTERS.with(|cell| {
        let mut footers = cell.borrow_mut();
        if footers.keys().any(|window| state.window(window).is_none()) {
            footers.retain(|window, _| state.window(window).is_some());
        }
    });
}

fn stepped_here(window: &str, seen: Seen, now: Instant, still: bool) -> Stepped {
    FOOTERS.with(|cell| {
        let mut footers = cell.borrow_mut();
        let stepped = step(footers.get(window).copied(), seen, now, still);
        match footers.get_mut(window) {
            Some(kept) => *kept = stepped.footer,
            None => {
                footers.insert(window.to_owned(), stepped.footer);
            }
        }
        stepped
    })
}

#[derive(IntoElement)]
struct Wake {
    after: Duration,
    redraw: crate::window::panes::Redraw,
}

impl RenderOnce for Wake {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Wake { after, redraw } = self;
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(after).await;
                let _ = cx.update(|window, cx| redraw.run(window, cx));
            })
            .detach();
        div().absolute()
    }
}

pub const LID_SHIFT: f32 = glyph::LID_SHIFT;
pub const LID_LIFT: f32 = glyph::LID_LIFT;
pub const LID_TILT: f32 = glyph::LID_TILT;

pub fn library_button(c: &Chrome) -> AnyElement {
    crate::library::thumbs::note(c.state, c.host.as_ref());
    crate::library::panel::prune(c.state, c.host.as_ref());
    prune_footers(c.state);
    let p = *c.p;
    let window = c.window.id.as_str();
    let open = crate::library::open(window);
    let shown = shown_downloads(c.state, &c.window.id);
    let blocked = shown.items.iter().any(awaits_keep);
    let downloading = c
        .state
        .downloads
        .items()
        .iter()
        .any(|download| download.is_active() && !download.paused);
    let finished = c
        .state
        .downloads
        .items()
        .iter()
        .any(|download| download.state == DownloadState::Finished);
    let state = button_state(blocked, downloading);
    let now = motion_clock::now();
    let still = motion_clock::still();
    if open {
        hover_preview::vanish_now(window);
    }
    let preview_blocked = hover_preview::blocked(c, !shown.items.is_empty());
    let hover = hover_preview::step(window, preview_blocked, now, still);
    let lifted = open || hover_preview::popover_open(c) || hover.shown;
    let Stepped { footer, wake_in } = stepped_here(
        window,
        Seen {
            open: lifted,
            state,
            finished,
        },
        now,
        still,
    );
    let quiet = !open && shown.items.is_empty();
    let preview = hover_preview::preview(c, &hover, &shown.items, button_size());
    let wake_in = match (wake_in, hover.wake_in) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    let tip = with_shortcut("Library", hint(c.state, "toggleLibrary"));
    let bounce = motion::kick_at(
        window,
        FOOTER_BOUNCE,
        now,
        glyph::bounce_length(footer.status.mark()),
    );
    let bouncing = bounce.is_some();
    let (boxed, boxing) = footer.boxed.shown(now);
    let (status, statusing) = footer.shown_status.shown(now);
    let (lid, lidding) = footer.lid.value(now);
    let replacing = footer.replaced.map(|(old, at)| {
        let mut swap = Swap::new(true);
        swap.set(false, at, false);
        let (gone, going) = swap.shown(now);
        let mut swap = Swap::new(false);
        swap.set(true, at, false);
        let (came, coming) = swap.shown(now);
        (old, gone, came, going || coming)
    });
    let animating = bouncing
        || hover.animating
        || boxing
        || statusing
        || lidding
        || replacing.is_some_and(|(_, _, _, moving)| moving);
    let tint = if state == ButtonState::Blocked {
        p.panel_text.warning_glyph
    } else {
        p.downloads_tint
    };
    let frame = button_size();
    let shown = |mark: Mark| Shown::new(mark, GLYPH, tint);
    let box_family = glyph::layered(
        frame,
        shown(glyph::ARCHIVE).lid(lid).family(Family {
            scale: boxed.scale,
            opacity: boxed.opacity,
        }),
    );
    let status_family = |mark: Mark, scale: f32, opacity: f32, bounce: Option<motion::Kick>| {
        glyph::layered(
            frame,
            shown(mark).kick(bounce).family(Family {
                scale: status.scale * scale,
                opacity: status.opacity * opacity,
            }),
        )
    };
    let status_glyphs = match replacing {
        Some((old, gone, came, _)) => vec![
            status_family(old.mark(), gone.scale, gone.opacity, None),
            status_family(footer.status.mark(), came.scale, came.opacity, bounce),
        ],
        None => vec![status_family(footer.status.mark(), 1.0, 1.0, bounce)],
    };
    let pressed_window = window.to_owned();
    let redraw = crate::window::panes::redraw_here();
    div()
        .id("library-button")
        .debug_selector(|| "library-button".into())
        .a11y_button(label(state))
        .a11y_toggled(open)
        .flex_none()
        .relative()
        .size(px(button_size()))
        .rounded(px(DOWNLOADS_RADIUS))
        .when(open, |this| this.bg(p.toolbar_pressed))
        .map(|this| TabControl::hover_wash(this, p.toolbar_hover))
        .map(|this| TabControl::press_wash(this, p.toolbar_pressed))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            motion::start_bounce(
                &pressed_window,
                FOOTER_BOUNCE,
                motion_clock::now(),
                motion_clock::still(),
            );
            redraw.run(window, cx);
        })
        .on_hover(hover_preview::button_hover(
            window.to_owned(),
            preview_blocked,
            c.ui.menu.is_some(),
        ))
        .children(hover_preview::left_probe(c))
        .on_click({
            let emit = c.emit.clone();
            let window = window.to_owned();
            move |_, w, cx| {
                hover_preview::vanish_now(&window);
                emit.send(Msg::Library(LibraryMsg::Toggle(EntryCause::Button)), w, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let emit = c.emit.clone();
            let window_key = window.to_owned();
            move |event, window, cx| {
                cx.stop_propagation();
                hover_preview::quiet_now(&window_key);
                emit.send(
                    Msg::Menu(Some((MenuTarget::DownloadsButton, event.position))),
                    window,
                    cx,
                );
            }
        })
        .on_a11y_action(gpui::accesskit::Action::ShowContextMenu, {
            let emit = c.emit.clone();
            let window_key = window.to_owned();
            move |_, window, cx| {
                hover_preview::quiet_now(&window_key);
                let at = window.mouse_position();
                emit.send(
                    Msg::Menu(Some((MenuTarget::DownloadsButton, at))),
                    window,
                    cx,
                );
            }
        })
        .when(
            quiet && !matches!(c.ui.menu, Some((MenuTarget::DownloadsButton, _))),
            |this| this.tooltip(tooltip(tip, c.p)),
        )
        .when(boxed.opacity > 0.0, |this| this.child(box_family))
        .when(status.opacity > 0.0, |this| this.children(status_glyphs))
        .children(preview)
        .when(animating, |this| {
            this.child(Effects::new(c.emit, Vec::new(), true))
        })
        .child(glyph::Warm {
            rail_point: crate::library::rail::GLYPH,
            footer_point: GLYPH,
        })
        .when_some(wake_in, |this, after| {
            this.child(Wake {
                after,
                redraw: crate::window::panes::redraw_here(),
            })
        })
        .into_any_element()
}

pub const FOOTER_BOUNCE: &str = "footer";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_press_mid_bounce_carries_on_from_where_the_glyph_is() {
        let start = Instant::now();
        let window = "footer-repress";
        let length = motion::Kick::length(0);
        motion::start_bounce(window, FOOTER_BOUNCE, start, false);
        let press_at = start + Duration::from_millis(60);
        let before = motion::kick_at(window, FOOTER_BOUNCE, press_at, length)
            .expect("bouncing")
            .scale(0);
        assert!((before - 1.0).abs() > 0.02, "{before}");
        motion::start_bounce(window, FOOTER_BOUNCE, press_at, false);
        let after = motion::kick_at(window, FOOTER_BOUNCE, press_at, length)
            .expect("bouncing again")
            .scale(0);
        assert!((after - before).abs() < 1e-3, "{before} then {after}");
        let next = motion::kick_at(
            window,
            FOOTER_BOUNCE,
            press_at + Duration::from_millis(8),
            length,
        )
        .expect("still bouncing")
        .scale(0);
        assert!((next - after).abs() < 0.05, "{after} then {next}");
        motion::forget_window(window);
    }

    struct Look;

    impl Drop for Look {
        fn drop(&mut self) {
            ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        }
    }

    fn listed_look() -> Look {
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Override(
            Box::new(ardia_theme::theme_look::ThemeLook {
                layout: ardia_theme::theme_look::LayoutOptions {
                    profile_title: ardia_theme::theme_look::ProfileTitle::List,
                    ..Default::default()
                },
                ..Default::default()
            }),
        ));
        Look
    }

    #[test]
    fn with_no_theme_the_button_keeps_todays_size() {
        ardia_theme::theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let _look = Look;
        assert_eq!(button_size(), crate::sidebar::header::DOWNLOADS_SIZE);
    }

    #[test]
    fn the_listed_theme_fits_the_button_to_its_footer_slot() {
        let _look = listed_look();
        assert_eq!(button_size(), 32.0);
        assert_eq!(button_size(), crate::sidebar::footer::footer_slot().size);
    }

    #[test]
    fn a_download_waiting_for_review_outranks_one_in_progress() {
        assert_eq!(button_state(true, true), ButtonState::Blocked);
        assert_eq!(button_state(false, true), ButtonState::Downloading);
        assert_eq!(button_state(false, false), ButtonState::Resting);
    }

    fn seen(open: bool, state: ButtonState, finished: bool) -> Seen {
        Seen {
            open,
            state,
            finished,
        }
    }

    #[test]
    fn the_glyph_says_open_then_review_then_downloading_then_just_finished() {
        assert_eq!(
            footer_glyph(true, ButtonState::Blocked, true),
            FooterGlyph::Open
        );
        assert_eq!(
            footer_glyph(false, ButtonState::Blocked, true),
            FooterGlyph::Blocked
        );
        assert_eq!(
            footer_glyph(false, ButtonState::Downloading, true),
            FooterGlyph::Downloading
        );
        assert_eq!(
            footer_glyph(false, ButtonState::Resting, true),
            FooterGlyph::Finished
        );
        assert_eq!(
            footer_glyph(false, ButtonState::Resting, false),
            FooterGlyph::Idle
        );
    }

    #[test]
    fn a_finished_download_shows_its_check_for_the_hold_then_the_box_returns() {
        let start = Instant::now();
        let first = step(
            None,
            seen(false, ButtonState::Downloading, false),
            start,
            false,
        );
        assert_eq!(first.footer.glyph, FooterGlyph::Downloading);
        let at = start + Duration::from_secs(1);
        let done = step(
            Some(first.footer),
            seen(false, ButtonState::Resting, true),
            at,
            false,
        );
        assert_eq!(done.footer.glyph, FooterGlyph::Finished);
        assert_eq!(done.wake_in, Some(FINISHED_HOLD));
        let (old, _) = done
            .footer
            .replaced
            .expect("the status glyph is replaced in place");
        assert_eq!(old, FooterGlyph::Downloading);
        let held = step(
            Some(done.footer),
            seen(false, ButtonState::Resting, true),
            at + Duration::from_millis(2000),
            false,
        );
        assert_eq!(held.footer.glyph, FooterGlyph::Finished);
        assert_eq!(held.wake_in, None);
        let after = at + FINISHED_HOLD;
        let back = step(
            Some(held.footer),
            seen(false, ButtonState::Resting, true),
            after,
            false,
        );
        assert_eq!(back.footer.glyph, FooterGlyph::Idle);
        let (boxed, moving) = back.footer.boxed.shown(after + Duration::from_millis(40));
        assert!(moving && boxed.scale < 1.0 && boxed.opacity < 1.0);
        let (gone, _) = back.footer.shown_status.shown(after + SWAP_OUT);
        assert_eq!(gone.opacity, 0.0);
    }

    #[test]
    fn opening_lifts_the_lid_and_reduce_motion_jumps_it() {
        let start = Instant::now();
        let idle = step(None, seen(false, ButtonState::Resting, false), start, false);
        assert_eq!(idle.footer.glyph, FooterGlyph::Idle);
        let opened = step(
            Some(idle.footer),
            seen(true, ButtonState::Resting, false),
            start,
            false,
        );
        let (lid, moving) = opened.footer.lid.value(start + Duration::from_millis(50));
        assert!(moving && lid > 0.0);
        let shut = step(
            Some(opened.footer),
            seen(false, ButtonState::Resting, false),
            start,
            true,
        );
        assert_eq!(shut.footer.lid.value(start), (0.0, false));
    }

    #[test]
    fn a_first_look_at_a_quiet_button_is_still() {
        let start = Instant::now();
        let first = step(None, seen(false, ButtonState::Resting, true), start, false);
        assert_eq!(first.footer.glyph, FooterGlyph::Idle);
        assert_eq!(first.wake_in, None);
        assert!(!first.footer.boxed.shown(start).1);
        assert!(!first.footer.shown_status.shown(start).1);
    }

    #[test]
    fn voice_over_hears_what_the_button_is_doing() {
        assert_eq!(label(ButtonState::Resting), "Library");
        assert_eq!(label(ButtonState::Downloading), "Library, downloading");
        assert_eq!(
            label(ButtonState::Blocked),
            "Library, download needs review"
        );
    }
}
