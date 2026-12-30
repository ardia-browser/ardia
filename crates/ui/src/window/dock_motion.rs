use std::time::{Duration, Instant};

use state::model::EffectiveLayout;
use theme::motion::Spring;

use crate::content::auto_hide::{PageGlide, ToolbarHeight};
use crate::sidebar::tab_strip::{PeekReveal, PeekSurface, cover_page, hold_peek, peek_reveal};
use crate::window::browser_window::BrowserWindowView;
use crate::window::layout::ChromeLayout;
use crate::window::motion::{DockMove, PEEK_MOVE};

#[derive(Clone, Debug)]
pub(super) struct DockSlide {
    duration: Duration,
    resize_ack: Option<Duration>,
    held_counted: bool,
    strip: Option<StripLanding>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct StripLanding {
    pub inset: f32,
    pub page: f32,
    pub cover: f32,
}

impl StripLanding {
    fn position(self, inset: f32, target: f32, dock: f32) -> Self {
        let top = theme::layout::tab_strip::CARD_TOP;
        let showing = target > 0.5;
        let t = if showing { dock } else { 1.0 - dock };
        let to = if showing { top } else { inset };
        let mix = |from: f32, to: f32| (from + (to - from) * t).round();
        Self {
            inset: mix(self.inset, inset),
            page: mix(self.page, to),
            cover: mix(self.cover, to),
        }
    }
}

impl BrowserWindowView {
    pub(super) fn cancel_sidebar_resize(&mut self, window: &gpui::Window, cx: &gpui::App) {
        let Some(dragged) = self.ui.sidebar_drag.take() else {
            return;
        };
        if self.reduce_motion(cx) {
            return;
        }
        let width = crate::scale::points(window.viewport_size().width);
        let saved = self.state.sidebar_width(Some(width));
        let drawn = self.layout.map_or(dragged, |layout| layout.sidebar_width);
        self.sidebar_return.snap(drawn);
        let (duration, curve) = PEEK_MOVE;
        self.sidebar_return
            .go(saved, duration, curve, crate::sidebar::motion_clock::now());
    }

    pub(super) fn sidebar_width_at(&mut self, width: f32, now: Instant) -> f32 {
        if let Some(dragged) = self.ui.sidebar_drag {
            return dragged;
        }
        let saved = self.state.sidebar_width(Some(width));
        if !self.sidebar_return.running(now) {
            return saved;
        }
        if crate::sidebar::motion_clock::still() || self.sidebar_return.target() != saved {
            self.sidebar_return.snap(saved);
        }
        self.sidebar_return.value(now)
    }

    pub(super) fn refresh_dock_resize_ack(&mut self, now: Instant) {
        if self.dock.running(now) {
            let ack = self.single_page_resize_ack();
            if let Some(slide) = &mut self.dock_slide {
                slide.resize_ack = ack;
            }
        }
    }

    pub(crate) fn dock_holds_page(&mut self, now: Instant) -> bool {
        if !self.dock.running(now)
            || self.state.effective_layout(self.window_id.as_str()) == EffectiveLayout::TopStrip
        {
            return false;
        }
        let Some(slide) = self.dock_slide.as_mut() else {
            return false;
        };
        if slide.resize_ack.is_none_or(|ack| ack <= slide.duration) {
            return false;
        }
        if !slide.held_counted {
            slide.held_counted = true;
            telemetry::counts::count("sidebar_slides_held_page_width");
        }
        true
    }

    fn single_page_resize_ack(&self) -> Option<Duration> {
        let tabs = self.visible_tabs();
        let [tab] = tabs.as_slice() else {
            return None;
        };
        self.host.resize_ack_latency(&tab.id)
    }

    pub(super) fn moving_strip(&self, inset: f32, now: Instant) -> Option<StripLanding> {
        if !self.dock.running(now) {
            return None;
        }
        let strip = self.dock_slide.as_ref()?.strip?;
        Some(strip.position(inset, self.dock.target(), self.dock.value(now)))
    }

    fn strip_landing(&self) -> Option<StripLanding> {
        let layout = self
            .layout
            .filter(|l| l.layout == EffectiveLayout::TopStrip)?;
        let slide = crate::sidebar::tab_strip::with_peek(&self.window_id, |peek| peek.drawn);
        let cover = layout.strip_cover(slide);
        (cover > layout.card.y || layout.strip_landing.is_some()).then_some(StripLanding {
            inset: layout.frame.inset,
            page: layout.card.y,
            cover,
        })
    }

    pub(super) fn move_dock(
        &mut self,
        movement: DockMove,
        target: f32,
        peek_out: f32,
        now: Instant,
    ) {
        let floating = self.float_morph.value(now) > 0.0;
        let mut strip = None;
        match movement {
            DockMove::Jump => {
                self.dock.snap(target);
                self.float_morph.snap(0.0);
                self.float_peek.snap(0.0);
            }
            DockMove::Slide => {
                strip = self.strip_landing();
                if strip.is_some() {
                    self.dock.snap(1.0 - target);
                    crate::sidebar::tab_strip::reset_peek(&self.window_id);
                }
                self.dock.go_spring(target, Spring::STRIP_DOCK, now);
            }
            DockMove::HoverToDock if !floating => {
                self.float_peek.snap(peek_out);
                self.float_morph.snap(1.0);
                self.float_morph.go_spring(0.0, Spring::SIDEBAR_DOCK, now);
                self.dock.go_spring(target, Spring::SIDEBAR_DOCK, now);
            }
            DockMove::HoverToDock | DockMove::Spring if floating => {
                if target > 0.5 {
                    self.float_peek.snap(self.float_peek.value(now));
                    self.float_morph.go_spring(0.0, Spring::SIDEBAR_DOCK, now);
                } else {
                    let (duration, curve) = PEEK_MOVE;
                    self.float_peek.go(0.0, duration, curve, now);
                    self.float_morph.go_spring(1.0, Spring::SIDEBAR_DOCK, now);
                }
                self.dock.go_spring(target, Spring::SIDEBAR_DOCK, now);
            }
            DockMove::HoverToDock | DockMove::Spring => {
                self.dock.go_spring(target, Spring::SIDEBAR_DOCK, now);
            }
        }
        self.dock_slide = self.dock.ends_at().map(|end| {
            let resize_ack = self.single_page_resize_ack();
            if let Some(ack) = resize_ack {
                telemetry::perf::sample(
                    "sidebar_slide_page_resize_ack",
                    ack.as_secs_f64() * 1000.0,
                );
            }
            DockSlide {
                duration: end.saturating_duration_since(now),
                resize_ack,
                held_counted: false,
                strip,
            }
        });
        if target > 0.5 {
            self.peek.snap(0.0);
        }
    }

    pub(super) fn settle_float_morph(&mut self, now: Instant) {
        let floating = self.float_morph.value(now) > 0.0 || self.float_peek.value(now) > 0.0;
        if floating && !self.float_morph.running(now) && !self.float_peek.running(now) {
            self.float_morph.snap(0.0);
            self.float_peek.snap(0.0);
        }
    }

    #[cfg(test)]
    pub(crate) fn snap_dock(&mut self, value: f32) {
        self.dock.snap(value);
        self.float_morph.snap(0.0);
        self.float_peek.snap(0.0);
    }

    pub(super) fn strip_peek_reveal(
        &self,
        shown: bool,
        layout: &ChromeLayout,
        window: &gpui::Window,
        cx: &gpui::App,
        now: Instant,
    ) -> PeekReveal {
        if shown {
            let held = self.peek_holders().downloads;
            hold_peek(&self.window_id, held, window.mouse_position(), layout, now);
        }
        peek_reveal(&self.window_id, shown, self.reduce_motion(cx), now)
    }

    pub(super) fn page_glide(
        &self,
        toolbar: Option<&ToolbarHeight>,
        layout: &ChromeLayout,
        now: Instant,
    ) -> PageGlide {
        PageGlide {
            overhang: toolbar
                .map_or(0.0, |height| height.page.overhang)
                .max(self.strip_slide_overhang(layout, now)),
        }
    }

    pub(super) fn cover_page(
        &self,
        (card_view, strip_view): (gpui::AnyElement, Option<gpui::AnyElement>),
        chrome: &crate::window::chrome::Chrome,
        page: crate::window::layout::Rect,
        cover: f32,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> [Option<gpui::AnyElement>; 2] {
        let surface = PeekSurface {
            keep_active: self.holds_key_appearance(cx),
            painted: self.backdrop.panel_fallback(window),
        };
        cover_page(card_view, strip_view, chrome, page, cover, surface)
    }

    fn strip_slide_overhang(&self, layout: &ChromeLayout, now: Instant) -> f32 {
        let web_page = self
            .state
            .active_tab(self.window_id.as_str())
            .is_some_and(|tab| !tab.url.is_empty());
        if layout.layout == EffectiveLayout::TopStrip && web_page && self.dock.running(now) {
            (layout.unreserved_card.y - layout.frame.inset).max(0.0)
        } else {
            0.0
        }
    }

    pub(crate) fn dock_moving(&self, now: Instant) -> bool {
        self.dock.running(now) || self.float_morph.running(now) || self.float_peek.running(now)
    }
}

#[cfg(test)]
mod tests {
    use super::StripLanding;

    #[test]
    fn every_peek_landing_keeps_the_page_under_the_toolbar_through_a_reversal() {
        let top = theme::layout::tab_strip::CARD_TOP;
        for inset in [0.0, 9.0, 12.0] {
            for cover in inset as u32..=top as u32 {
                let start = StripLanding {
                    inset,
                    page: inset,
                    cover: cover as f32,
                };
                for turn in 0..=100 {
                    let at = start.position(9.0, 1.0, turn as f32 / 100.0);
                    assert!((inset..=top).contains(&at.page));
                    assert!((start.cover..=top).contains(&at.cover));
                    assert_eq!(at.position(inset, 0.0, 1.0), at);
                    let mut last = at;
                    for step in 1..=100 {
                        let next = at.position(inset, 0.0, 1.0 - step as f32 / 100.0);
                        assert!((next.inset..=last.page).contains(&next.page));
                        assert!((next.page..=last.cover).contains(&next.cover));
                        last = next;
                    }
                    assert_eq!((last.inset, last.page, last.cover), (inset, inset, inset));
                }
            }
        }
    }
}
