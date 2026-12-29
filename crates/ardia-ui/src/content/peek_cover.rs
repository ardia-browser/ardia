use ardia_state::WindowId;
use gpui::{App, IntoElement, Styled, Window};

use crate::scale::px;
use crate::window::layout::Rect;

pub(crate) fn around(whole: Rect, holes: &[Rect]) -> Vec<Rect> {
    holes.iter().fold(vec![whole], |pieces, hole| {
        pieces
            .into_iter()
            .flat_map(|piece| {
                let (left, right) = (
                    hole.x.clamp(piece.x, piece.right()),
                    hole.right().clamp(piece.x, piece.right()),
                );
                let (top, bottom) = (
                    hole.y.clamp(piece.y, piece.bottom()),
                    hole.bottom().clamp(piece.y, piece.bottom()),
                );
                if right <= left || bottom <= top {
                    return vec![piece];
                }
                [
                    Rect::new(piece.x, piece.y, piece.w, top - piece.y),
                    Rect::new(piece.x, bottom, piece.w, piece.bottom() - bottom),
                    Rect::new(piece.x, top, left - piece.x, bottom - top),
                    Rect::new(right, top, piece.right() - right, bottom - top),
                ]
                .into_iter()
                .filter(|piece| piece.w > 0.0 && piece.h > 0.0)
                .collect()
            })
            .collect()
    })
}

pub(crate) fn cover(
    window: WindowId,
    area: Rect,
    toolbar_height: f32,
    settled: bool,
    close: Option<impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static>,
) -> impl IntoElement {
    let open = settled && close.is_some();
    gpui::canvas(
        move |bounds, frame, _| {
            let block = |bounds, frame: &mut Window| {
                frame.insert_hitbox(bounds, gpui::HitboxBehavior::BlockMouse)
            };
            let at = |rect: Rect| {
                gpui::Bounds::new(
                    gpui::point(px(rect.x), px(rect.y)),
                    gpui::size(px(rect.w), px(rect.h)),
                )
            };
            let points = |bounds: gpui::Bounds<gpui::Pixels>| {
                Rect::new(
                    crate::scale::points(bounds.origin.x),
                    crate::scale::points(bounds.origin.y),
                    crate::scale::points(bounds.size.width),
                    crate::scale::points(bounds.size.height),
                )
            };
            let whole = points(bounds);
            let below = Rect::new(
                whole.x,
                whole.y + toolbar_height,
                whole.w,
                whole.h - toolbar_height,
            );
            block(at(below), frame);
            let buttons: Vec<Rect> = if open {
                crate::content::toolbar_extensions::take_drawn_buttons(&window)
                    .into_iter()
                    .map(points)
                    .collect()
            } else {
                Vec::new()
            };
            let band = Rect::new(whole.x, whole.y, whole.w, toolbar_height);
            around(band, &buttons)
                .into_iter()
                .map(|piece| block(at(piece), frame))
                .collect::<Vec<_>>()
        },
        move |_, band, frame, _| {
            let Some(close) = close else {
                return;
            };
            frame.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, frame, cx| {
                if phase.bubble()
                    && event.button == gpui::MouseButton::Left
                    && band.iter().any(|piece| piece.is_hovered(frame))
                {
                    cx.stop_propagation();
                    close(event, frame, cx);
                }
            });
        },
    )
    .absolute()
    .left(px(area.x))
    .top(px(area.y))
    .w(px(area.w))
    .h(px(area.h))
}
