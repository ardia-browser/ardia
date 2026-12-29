use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::window::place_at::PlaceAt;
use ardia_theme::motion::{Spring, SpringCurve};
use gpui::{AnyElement, CursorStyle, IntoElement, MouseButton, Styled, div, prelude::*};

use crate::msg::{Emit, Msg};
use crate::primitives::controls::EmptyDrag;
use crate::window::layout::Rect;

pub const BAND: f32 = 36.0;
pub const BAND_SCALE: f32 = 90.0;

pub fn band(over: f32) -> f32 {
    BAND * (1.0 - (-over / BAND_SCALE).exp())
}

pub fn unband(stretch: f32) -> f32 {
    -BAND_SCALE * (1.0 - stretch.min(BAND - 0.01) / BAND).ln()
}

pub fn rubber_band(width: f32, min: f32, max: f32) -> f32 {
    if width > max {
        max + band(width - max)
    } else if width < min {
        min - band(min - width)
    } else {
        width
    }
}

pub fn unstretch(width: f32, min: f32, max: f32) -> f32 {
    if width > max {
        max + unband(width - max)
    } else if width < min {
        min - unband(min - width)
    } else {
        width
    }
}

const SETTLED_WITHIN: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSpring {
    from: f32,
    to: f32,
    start: Instant,
    lasts: Duration,
    curve: SpringCurve,
    held: bool,
}

impl EdgeSpring {
    pub fn back(from: f32, to: f32, now: Instant) -> Option<Self> {
        let stretch = (from - to).abs();
        if stretch <= SETTLED_WITHIN {
            return None;
        }
        let curve = Spring::SIDEBAR_EDGE.snapshot();
        Some(EdgeSpring {
            from,
            to,
            start: now,
            lasts: Duration::from_secs_f64(
                curve.settling_time(f64::from(SETTLED_WITHIN / stretch)),
            ),
            curve,
            held: false,
        })
    }

    pub fn hold(&mut self, at: f32) {
        self.from = at;
        self.held = true;
    }

    pub fn let_go(self, now: Instant) -> Option<Self> {
        if self.held {
            Self::back(self.from, self.to, now)
        } else {
            Some(self)
        }
    }

    pub fn moving(&self) -> bool {
        !self.held
    }

    pub fn width(&self, saved: f32, now: Instant) -> Option<f32> {
        if (saved - self.to).abs() >= 0.5 {
            return None;
        }
        if self.held {
            return Some(self.from);
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.lasts {
            return None;
        }
        let moved = self.curve.value(elapsed.as_secs_f64(), 0.0) as f32;
        Some(self.from + (self.to - self.from) * moved)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Grab {
    from_edge: f32,
}

crate::window::forget::window_state! {
    static GRABS: HashMap<String, Grab>;
}

pub fn cancel(window: &str, gpui_window: &mut gpui::Window, cx: &mut gpui::App) -> bool {
    if cx.active_drag_value::<SidebarResizeDrag>().is_none() {
        return false;
    }
    cx.stop_active_drag(gpui_window);
    GRABS.with(|grabs| grabs.borrow_mut().remove(window));
    true
}

pub struct SidebarResizeDrag;

pub struct HandleSpec {
    pub window: String,
    pub rect: Rect,
    pub trailing: bool,
    pub sidebar_x: f32,
    pub sidebar_width: f32,
    pub springing: bool,
}

pub fn resize_handle(emit: &Emit, spec: HandleSpec) -> AnyElement {
    let HandleSpec {
        window: key,
        rect,
        trailing,
        sidebar_x,
        sidebar_width,
        springing,
    } = spec;
    let move_emit = emit.clone();
    let down_emit = emit.clone();
    let up_emit = emit.clone();
    let out_emit = emit.clone();
    let reset_emit = emit.clone();
    let down_key = key.clone();
    let move_key = key;
    div()
        .id("sidebar-resize")
        .debug_selector(|| "sidebar-resize".into())
        .place_at(rect)
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if crate::click_chain::down("sidebar-resize", event, window) >= 2 {
                reset_emit.send(
                    Msg::Store(ardia_state::Action::UpdateSettings {
                        patch: ardia_state::settings::SettingsPatch::new().set(
                            "sidebarWidth",
                            f64::from(ardia_theme::theme_look::home_sidebar_width()),
                        ),
                        from_sync: false,
                    }),
                    window,
                    cx,
                );
                return;
            }
            let x = crate::scale::points(event.position.x);
            let edge = if trailing {
                sidebar_x
            } else {
                sidebar_x + sidebar_width
            };
            let mut from_edge = if trailing { edge - x } else { x - edge };
            if springing {
                let limit = ardia_theme::layout::sidebar_width_limit(Some(crate::scale::points(
                    window.viewport_size().width,
                )));
                let pulled =
                    unstretch(sidebar_width, ardia_theme::layout::SIDEBAR_MIN_WIDTH, limit);
                from_edge -= pulled - sidebar_width;
                down_emit.send(Msg::SidebarEdgeHeld(sidebar_width), window, cx);
            }
            GRABS.with(|g| g.borrow_mut().insert(down_key.clone(), Grab { from_edge }));
        })
        .on_drag(SidebarResizeDrag, |_, _, _, cx| cx.new(|_| EmptyDrag))
        .on_drag_move(
            move |event: &gpui::DragMoveEvent<SidebarResizeDrag>, window, cx| {
                let x = crate::scale::points(event.event.position.x);
                let grab = GRABS.with(|g| g.borrow().get(&move_key).copied().unwrap_or_default());
                let width = if trailing {
                    sidebar_x + sidebar_width - x - grab.from_edge
                } else {
                    x - sidebar_x - grab.from_edge
                };
                move_emit.send(Msg::SidebarWidth(width.max(0.0)), window, cx);
            },
        )
        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
            up_emit.send(Msg::SidebarResized, window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            out_emit.send(Msg::SidebarResized, window, cx)
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_stretches_past_its_limits_with_resistance() {
        assert_eq!(rubber_band(250.0, 160.0, 400.0), 250.0);
        let past = rubber_band(490.0, 160.0, 400.0);
        assert!(past > 400.0 && past < 400.0 + BAND);
        let under = rubber_band(100.0, 160.0, 400.0);
        assert!(under < 160.0 && under > 160.0 - BAND);
    }

    #[test]
    fn unstretch_undoes_the_band() {
        for pulled in [100.0, 250.0, 450.0] {
            let stretched = rubber_band(pulled, 160.0, 400.0);
            assert!((unstretch(stretched, 160.0, 400.0) - pulled).abs() < 0.01);
        }
    }
}
