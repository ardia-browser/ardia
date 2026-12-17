use gpui::{AnyElement, IntoElement, canvas, deferred, div, prelude::*};

use super::{ACTIVE_DOT, Dot, Opens, REACHABLE, TUNNEL_GAP, moving, over_dots, wheel, with_wheel};
use crate::content::web_slot::page_hole;
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;
use ardia_state::windows::WindowKind;
use ardia_theme::tokens::{radius, space};

const SEED: f32 = 6.0;
pub(super) const TAG_WIDTH: f32 = 200.0;
const TAG_HEIGHT: f32 = 26.0;
const LEAN: f32 = 0.4;

fn wanted(c: &Chrome) -> bool {
    c.window.kind != WindowKind::Incognito
        && c.state.profile_order.len() > 1
        && !ardia_theme::theme_look::hides("profile")
}

pub fn pill(c: &Chrome, child: AnyElement) -> AnyElement {
    let key = c.window.id.as_str().to_owned();
    if !wanted(c) {
        return child;
    }
    let probe_key = key.clone();
    let fan = corner_wheel(c);
    div()
        .id("profile-pill-wheel")
        .debug_selector(|| "profile-pill-wheel".into())
        .relative()
        .on_hover(move |over, window, _| {
            over_dots(&key, *over);
            window.refresh();
        })
        .child(child)
        .child(
            canvas(
                move |bounds, window, _| {
                    let moved = with_wheel(&probe_key, |w| w.pill.replace(bounds) != Some(bounds));
                    if moved || moving(&probe_key, motion_clock::now()) {
                        window.request_animation_frame();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .children(fan)
        .into_any_element()
}

fn corner_wheel(c: &Chrome) -> Option<AnyElement> {
    let key = c.window.id.as_str();
    let bounds = with_wheel(key, |w| w.pill)?;
    let ids = &c.state.profile_order;
    let center = bounds.center();
    let (x, y) = (
        crate::scale::points(center.x),
        crate::scale::points(center.y),
    );
    let dots: Vec<Dot> = ids
        .iter()
        .map(|_| Dot {
            x,
            y,
            size: SEED,
            color: c.p.mark.opacity(0.0),
        })
        .collect();
    let active = ids
        .iter()
        .position(|id| *id == c.window.profile_id)
        .unwrap_or(0);
    let allowed = crate::sidebar::drag::live_drag(key).is_none();
    wheel(
        c,
        ids,
        active,
        &dots,
        c.layout.width,
        0.0,
        allowed,
        Opens::Corner,
        crate::scale::points(bounds.bottom()) + TUNNEL_GAP,
    )
}

pub(super) fn place(
    root: gpui::Stateful<gpui::Div>,
    key: &str,
    x0: f32,
    y0: f32,
    held: bool,
) -> AnyElement {
    let origin = with_wheel(key, |w| w.pill).map_or((0.0, 0.0), |bounds| {
        (
            crate::scale::points(bounds.origin.x),
            crate::scale::points(bounds.origin.y),
        )
    });
    let root = root
        .absolute()
        .left(px(x0 - origin.0))
        .top(px(y0 - origin.1));
    if held {
        return root.into_any_element();
    }
    deferred(root).with_priority(2).into_any_element()
}

pub(super) fn holes(
    base: f32,
    pivot: (f32, f32),
    scale: f32,
    corner: f32,
    active: bool,
    shown: f32,
) -> Vec<AnyElement> {
    if shown < REACHABLE {
        return Vec::new();
    }
    let anchor = (base / 2.0 + pivot.0, base / 2.0 + pivot.1);
    let at = |x: f32, y: f32| {
        (
            anchor.0 + (x - anchor.0) * scale,
            anchor.1 + (y - anchor.1) * scale,
        )
    };
    let (left, top) = at(0.0, 0.0);
    let mut out = vec![
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .size(px(base * scale))
            .child(page_hole(corner * scale))
            .into_any_element(),
    ];
    if active {
        let (x, y) = at(base / 2.0, base + space::XXS + ACTIVE_DOT / 2.0);
        let dot = ACTIVE_DOT * scale;
        out.push(
            div()
                .absolute()
                .left(px(x - dot / 2.0))
                .top(px(y - dot / 2.0))
                .size(px(dot))
                .child(page_hole(dot / 2.0))
                .into_any_element(),
        );
    }
    out
}

pub(super) fn holed(plate: gpui::Div) -> gpui::Div {
    div()
        .relative()
        .child(page_hole(radius::badge() + 1.0))
        .child(plate)
}

pub(super) fn outward_tag(
    tag: gpui::Div,
    out: (f32, f32),
    at: (f32, f32),
    reach: f32,
    origin: (f32, f32),
) -> gpui::Div {
    let x = at.0 + out.0 * reach - origin.0;
    let y = at.1 + out.1 * reach - origin.1;
    let tag = tag.h(px(TAG_HEIGHT)).items_center();
    let tag = if out.0 < -LEAN {
        tag.left(px(x - TAG_WIDTH)).justify_end()
    } else if out.0 > LEAN {
        tag.left(px(x)).justify_start()
    } else {
        tag.left(px(x - TAG_WIDTH / 2.0))
    };
    if out.1 > LEAN {
        tag.top(px(y))
    } else if out.1 < -LEAN {
        tag.top(px(y - TAG_HEIGHT))
    } else {
        tag.top(px(y - TAG_HEIGHT / 2.0))
    }
}
