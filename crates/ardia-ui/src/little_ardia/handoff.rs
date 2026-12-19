use std::sync::Arc;
use std::time::Instant;

use ardia_state::{TabId, WindowId};
use ardia_theme::motion::duration;
use futures::future::{Either, select};
use gpui::{App, Bounds, Context, Global, Pixels, Window, point, px, size};

use super::{LittleArdiaWindowView, LittlePinch};
use crate::host::UiHost;
use crate::onboarding::intro_window::{HANDOFF, handoff_curve};
use crate::scale::{logical_point, logical_size};
use crate::sidebar::motion_clock;
use crate::window::layout::{ChromeLayout, Rect, little_ardia_layout};

struct Landing {
    target: WindowId,
    tab: TabId,
    source: Rect,
    display: Option<gpui::DisplayId>,
    started: Instant,
    cover: Option<u64>,
    host: Arc<dyn UiHost>,
}

impl Global for Landing {}

impl Drop for Landing {
    fn drop(&mut self) {
        if let Some(cover) = self.cover.take() {
            self.host.uncover_page(self.tab.clone(), cover, false);
        }
    }
}

fn spread_bounds(origin: Bounds<Pixels>, room: Bounds<Pixels>, zoom: f32) -> Bounds<Pixels> {
    let axis = |start: Pixels, length: Pixels, min: Pixels, available: Pixels| {
        let lengthened = px((length.as_f32() * zoom).round())
            .min(available)
            .max(length);
        let shift = px(((lengthened - length).as_f32() / 2.).round());
        let position = (start - shift).clamp(min, (min + available - lengthened).max(min));
        (position, lengthened)
    };
    let (x, width) = axis(
        origin.left(),
        origin.size.width,
        room.left(),
        room.size.width,
    );
    let (y, height) = axis(
        origin.top(),
        origin.size.height,
        room.top(),
        room.size.height,
    );
    Bounds::new(point(x, y), size(width, height))
}

impl LittleArdiaWindowView {
    pub(super) fn fit_spread(&mut self, zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        if zoom <= 1.0 && self.spread_origin.is_none() {
            return;
        }
        if window.is_fullscreen() {
            self.spread_origin = None;
            return;
        }
        let current = window.bounds();
        let frame = if zoom > 1.0 && !cx.reduce_motion() {
            let Some(display) = window.display(cx) else {
                return;
            };
            let origin = *self.spread_origin.get_or_insert(current);
            spread_bounds(origin, display.visible_bounds(), zoom)
        } else if let Some(origin) = self.spread_origin.take() {
            origin
        } else {
            return;
        };
        if frame != current {
            self.host.fit_little_ardia(window, frame, cx);
        }
    }

    pub(super) fn on_pinch(
        &mut self,
        event: &gpui::PinchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !window.is_fullscreen() {
            cx.stop_propagation();
        }
        let mut motion = LittlePinch {
            host: Arc::clone(&self.host),
            window: self.window_id.clone(),
            full_screen: window.is_fullscreen(),
            reduce: cx.reduce_motion(),
            leaving: &mut self.leaving,
            zoom: &mut self.zoom,
            promote: false,
            now: motion_clock::now(),
        };
        self.pinch.step(event, &mut motion);
        if motion.promote {
            self.promote_by_pinch(window, cx);
        }
        cx.notify();
    }

    fn promote_by_pinch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.state.active_tab(self.window_id.as_str()) else {
            return;
        };
        if cx.reduce_motion() {
            self.host.open_little_ardia_in_main(self.window_id.clone());
            return;
        }

        self.leaving = true;
        let tab = tab.id.clone();
        let host = Arc::clone(&self.host);
        let capture = host.cover_page(tab.clone(), false);
        cx.spawn_in(window, async move |view, cx| {
            let deadline = cx.background_executor().timer(duration::INSTANT);
            let (cover, late) = match select(capture, Box::pin(deadline)).await {
                Either::Left((reply, _)) => (reply.ok().flatten(), None),
                Either::Right((_, pending)) => (None, Some(pending)),
            };
            let mut cover = cover;
            let _ = view.update_in(cx, |view, window, cx| {
                let state = host.store().snapshot();
                if state
                    .active_tab(view.window_id.as_str())
                    .is_none_or(|active| active.id != tab)
                {
                    view.leaving = false;
                    view.zoom.settle(motion_clock::now());
                    cx.notify();
                    return;
                }
                let (width, height) = logical_size(window.viewport_size());
                let inset = state.settings.page_frame_inset(false, false);
                let (mut source, _) = little_ardia_layout(width, height, inset);
                let (x, y) = logical_point(window.bounds().origin);
                source.x += x;
                source.y += y;
                let display = window.display(cx).map(|d| d.id());
                host.open_little_ardia_in_main(view.window_id.clone());
                let moved = host.store().snapshot();
                if let Some(page) = moved.tab(tab.as_str())
                    && page.window_id != view.window_id
                {
                    cx.set_global(Landing {
                        target: page.window_id.clone(),
                        tab: tab.clone(),
                        source,
                        display,
                        started: motion_clock::now(),
                        cover: cover.take(),
                        host: Arc::clone(&host),
                    });
                } else {
                    view.leaving = false;
                    view.zoom.settle(motion_clock::now());
                    cx.notify();
                }
            });
            if let Some(pending) = late {
                cover = pending.await.ok().flatten();
            }
            if let Some(cover) = cover {
                host.uncover_page(tab, cover, false);
            }
        })
        .detach();
    }
}

pub(crate) fn cancel(target: &WindowId, cx: &mut App) {
    if cx
        .try_global::<Landing>()
        .is_some_and(|landing| &landing.target == target)
    {
        cx.remove_global::<Landing>();
    }
}

pub(crate) fn animate(
    target: &WindowId,
    active: Option<&TabId>,
    layout: &mut ChromeLayout,
    window: &Window,
    cx: &mut App,
    now: Instant,
) {
    let Some(landing) = cx
        .try_global::<Landing>()
        .filter(|landing| &landing.target == target)
    else {
        return;
    };
    let t = now.saturating_duration_since(landing.started).as_secs_f32() / HANDOFF;
    if active != Some(&landing.tab)
        || cx.reduce_motion()
        || landing.display != window.display(cx).map(|d| d.id())
    {
        cancel(target, cx);
        return;
    }
    if t >= 1.0 {
        let mut landing = cx.remove_global::<Landing>();
        if let Some(cover) = landing.cover.take() {
            landing.host.uncover_page(landing.tab.clone(), cover, true);
        }
        return;
    }
    let (x, y) = logical_point(window.bounds().origin);
    let from = landing.source;
    let to = layout.page();
    let p = handoff_curve(t);
    let mix = |a: f32, b: f32| a + (b - a) * p;
    layout.card = Rect::new(
        mix(from.x - x, to.x),
        mix(from.y - y, to.y) - layout.toolbar,
        mix(from.w, to.w),
        mix(from.h, to.h) + layout.toolbar,
    );
    window.request_animation_frame();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_keeps_the_center_until_it_reaches_the_usable_screen() {
        let rect = |x, y, w, h| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let screen = rect(40., 32., 1200., 800.);
        let center = rect(240., 132., 800., 600.);
        assert_eq!(
            spread_bounds(center, screen, 1.2),
            rect(160., 72., 960., 720.)
        );
        assert_eq!(
            spread_bounds(rect(40., 32., 800., 600.), screen, 1.2),
            rect(40., 32., 960., 720.)
        );
        assert_eq!(
            spread_bounds(rect(440., 232., 800., 600.), screen, 1.2),
            rect(280., 112., 960., 720.)
        );
        assert_eq!(spread_bounds(center, screen, 2.), screen);
    }
}
