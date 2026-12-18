use std::collections::HashMap;

use crate::scale::px;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub width: f32,
    pub zone: f32,
}

impl Snap {
    pub fn from_setting(snap: &ardia_state::chrome_motion::SidebarSnap) -> Option<Snap> {
        snap.target().map(|(width, zone)| Snap {
            width: width as f32,
            zone: zone as f32,
        })
    }
}

pub fn snapped(width: f32, snap: Option<Snap>) -> f32 {
    match snap {
        Some(snap) if (width - snap.width).abs() <= snap.zone => snap.width,
        _ => width,
    }
}

thread_local! {
    static SNAP: std::cell::Cell<Option<Snap>> = const { std::cell::Cell::new(None) };
}

pub fn set_snap(snap: &ardia_state::chrome_motion::SidebarSnap) {
    SNAP.with(|cell| cell.set(Snap::from_setting(snap)));
}

fn current_snap() -> Option<Snap> {
    SNAP.with(std::cell::Cell::get)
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
}

pub fn resize_handle(emit: &Emit, spec: HandleSpec) -> AnyElement {
    let HandleSpec {
        window: key,
        rect,
        trailing,
        sidebar_x,
        sidebar_width,
    } = spec;
    let move_emit = emit.clone();
    let up_emit = emit.clone();
    let out_emit = emit.clone();
    let reset_emit = emit.clone();
    let down_key = key.clone();
    let move_key = key;
    div()
        .id("sidebar-resize")
        .debug_selector(|| "sidebar-resize".into())
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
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
            let from_edge = if trailing { edge - x } else { x - edge };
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
                move_emit.send(
                    Msg::SidebarWidth(snapped(width.max(0.0), current_snap())),
                    window,
                    cx,
                );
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
        let stretched = rubber_band(450.0, 160.0, 400.0);
        assert!((unstretch(stretched, 160.0, 400.0) - 450.0).abs() < 0.01);
    }

    #[test]
    fn with_no_snap_the_dragged_width_is_kept() {
        let off = Snap::from_setting(&ardia_state::chrome_motion::SidebarSnap::default());
        assert_eq!(off, None);
        assert_eq!(snapped(233.0, off), 233.0);
    }

    #[test]
    fn a_width_inside_the_zone_snaps_to_the_target() {
        let snap = Some(Snap {
            width: 228.0,
            zone: 8.0,
        });
        assert_eq!(snapped(220.0, snap), 228.0);
        assert_eq!(snapped(236.0, snap), 228.0);
        assert_eq!(snapped(219.5, snap), 219.5);
        assert_eq!(snapped(236.5, snap), 236.5);
    }

    #[test]
    fn a_snap_setting_needs_both_width_and_zone() {
        use ardia_state::chrome_motion::SidebarSnap;
        let both = SidebarSnap {
            width: Some(228.0),
            zone: Some(8.0),
        };
        assert_eq!(
            Snap::from_setting(&both),
            Some(Snap {
                width: 228.0,
                zone: 8.0
            })
        );
        let half = SidebarSnap {
            width: Some(228.0),
            zone: None,
        };
        assert_eq!(Snap::from_setting(&half), None);
    }

    #[test]
    fn a_zero_zone_snaps_only_the_exact_width() {
        let snap = Some(Snap {
            width: 240.0,
            zone: 0.0,
        });
        assert_eq!(snapped(240.0, snap), 240.0);
        assert_eq!(snapped(240.5, snap), 240.5);
    }
}
