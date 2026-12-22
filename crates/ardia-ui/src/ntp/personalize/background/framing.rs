use std::cell::Cell;

use gpui::{Div, Entity, ParentElement, Styled, div, prelude::*};

use super::{PersonalizeCorner, Target, label, row};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, EmptyDrag, IconButton, PushButton, Slider};
use crate::primitives::icons::Icon;
use crate::primitives::tokens::{space, typography::TextRole};
use crate::scale::{logical_point, px};
use crate::wallpaper::{Backdrop, Frame, paint};

const MAX_HEIGHT: f32 = 224.;

struct Pan {
    editor: gpui::EntityId,
    pointer: Cell<gpui::Point<gpui::Pixels>>,
    start: Frame,
}

fn shifted(value: f32, movement: f32, excess: f32) -> f32 {
    if excess <= f32::EPSILON {
        return value;
    }
    (value - movement / excess).clamp(0., 1.)
}

pub(super) fn editor(
    corner: &PersonalizeCorner,
    target: Target,
    edit: Entity<Option<Frame>>,
    backdrop: Backdrop,
) -> Div {
    let p = &corner.p;
    let frame = backdrop.frame;
    let aspect = if backdrop.window_background {
        corner.window_aspect
    } else {
        corner.page.w / corner.page.h.max(1.)
    }
    .max(f32::EPSILON);
    let width = (corner.panel_width() - 2. * super::super::PANEL_PAD)
        .max(1.)
        .min(MAX_HEIGHT * aspect);
    let height = width / aspect;
    let rect = paint::image_rect(&backdrop, width, height);
    let (overflow_x, overflow_y) = (rect.w - width, rect.h - height);
    let drag = edit.clone();
    let preview = div()
        .id("wallpaper-preview")
        .a11y(Role::Image, "Wallpaper framing preview")
        .debug_selector(|| "wallpaper-preview".into())
        .relative()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .cursor(gpui::CursorStyle::OpenHand)
        .child(paint::preview(
            &backdrop,
            ardia_theme::tokens::radius::control(),
        ))
        .on_drag(
            Pan {
                editor: drag.entity_id(),
                pointer: Cell::default(),
                start: frame,
            },
            |pan, _, window, cx| {
                pan.pointer.set(window.mouse_position());
                cx.new(|_| EmptyDrag)
            },
        )
        .on_drag_move(move |event: &gpui::DragMoveEvent<Pan>, _, cx| {
            let pan = event.drag(cx);
            if pan.editor != drag.entity_id() {
                return;
            }
            let (dx, dy) = logical_point(event.event.position - pan.pointer.get());
            let next = Frame {
                x: shifted(pan.start.x, dx, overflow_x),
                y: shifted(pan.start.y, dy, overflow_y),
                zoom: pan.start.zoom,
            };
            drag.write(cx, Some(next));
        });
    let arrow = |title: &'static str, glyph, dx: f32, dy: f32| {
        let draft = edit.clone();
        let mut next = frame;
        next.x = shifted(frame.x, dx * overflow_x, overflow_x);
        next.y = shifted(frame.y, dy * overflow_y, overflow_y);
        IconButton::new(title, glyph, p)
            .label(title)
            .tooltip(title, p)
            .disabled(frame == next)
            .on_click(move |_, _, cx| draft.write(cx, Some(next)))
    };
    let zoom = edit.clone();
    let reset = edit.clone();
    let cancel = edit.clone();
    let percent = format!("{:.0}%", frame.zoom * 100.);
    div()
        .flex()
        .flex_col()
        .gap(px(space::L))
        .child(
            TextRole::Title
                .apply(div())
                .text_color(p.text)
                .child(crate::i18n::t("Adjust framing")),
        )
        .child(
            label("Drag the image or use the arrows to reposition it.", p)
                .text_color(p.text_secondary),
        )
        .child(div().flex().justify_center().child(preview))
        .child(
            row()
                .child(label("Zoom", p))
                .child(
                    div()
                        .flex_1()
                        .debug_selector(|| "wallpaper-zoom-track".into())
                        .child(
                            Slider::new("wallpaper-zoom", (frame.zoom - 1.) / 2., p)
                                .contained()
                                .steps(20)
                                .keyboard("Wallpaper zoom", percent.clone())
                                .on_change(move |value, _, cx| {
                                    zoom.write(
                                        cx,
                                        Some(Frame {
                                            zoom: 1. + 2. * value,
                                            ..frame
                                        }),
                                    )
                                }),
                        ),
                )
                .child(
                    TextRole::Supporting
                        .apply(div())
                        .text_color(p.text)
                        .child(percent),
                ),
        )
        .child(
            row()
                .child(label("Position", p))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .child(arrow("Move image left", Icon::ChevronLeft, -0.1, 0.))
                        .child(arrow("Move image right", Icon::ChevronRight, 0.1, 0.))
                        .child(arrow("Move image up", Icon::ChevronUp, 0., -0.1))
                        .child(arrow("Move image down", Icon::ChevronDown, 0., 0.1)),
                )
                .child(PushButton::new("wallpaper-center", "Center", p).on_click(
                    move |_, _, cx| {
                        reset.write(
                            cx,
                            Some(Frame {
                                zoom: frame.zoom,
                                ..Frame::default()
                            }),
                        )
                    },
                )),
        )
        .child(
            row()
                .justify_end()
                .child(
                    PushButton::new("wallpaper-cancel", "Cancel", p)
                        .selector("wallpaper-cancel")
                        .on_click(move |_, _, cx| cancel.write(cx, None)),
                )
                .child(
                    PushButton::new("wallpaper-apply", "Apply", p)
                        .selector("wallpaper-apply")
                        .kind(ButtonKind::Primary)
                        .on_click(move |_, _, cx| {
                            target.change(cx, |v| {
                                v.set_frame(frame);
                                v.contain = false;
                            });
                            edit.write(cx, None);
                        }),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::shifted;

    #[test]
    fn wallpaper_pan_never_exposes_the_edges_or_divides_by_zero() {
        for excess in [0., -1.] {
            assert_eq!(shifted(0.5, 100., excess), 0.5);
        }
        assert_eq!(shifted(0.5, 15., 60.), 0.25);
        assert_eq!(shifted(0.5, -15., 60.), 0.75);
        assert_eq!(shifted(0.5, 100., 60.), 0.);
        assert_eq!(shifted(0.5, -100., 60.), 1.);
    }
}
