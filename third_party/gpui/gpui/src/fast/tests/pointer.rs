//! `fast::pointer`: hover clears when the pointer leaves through the window edge.

use crate::{AppContext, InputEvent, InteractiveElement};
use crate::{
    Context, IntoElement, MouseMoveEvent, ParentElement, Render, Styled, TestAppContext, Window,
    div, point, px,
};

#[crate::test]
fn test_mouse_exited_on_window_edge_clears_hover(cx: &mut TestAppContext) {
    // A control flush with the window edge: the exit position (on the edge) is
    // still inside its bounds, so hit testing must ignore it after MouseExited.
    struct Controls;

    impl Render for Controls {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .id("close")
                    .size(px(40.))
                    .bg(crate::black())
                    .hover(|style| style.bg(crate::red())),
            )
        }
    }

    let window = cx.add_window(|_, _| Controls);
    let edge = point(px(10.), px(0.));
    let background = |window: &Window| {
        window
            .rendered_frame
            .scene
            .quads
            .first()
            .expect("close quad")
            .background
            .solid
    };

    cx.update_window(window.into(), |_, window, cx| {
        window.hovered.set(true);
        window.draw(cx);
        window.dispatch_event(
            MouseMoveEvent {
                position: edge,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.draw(cx);
        assert_eq!(background(window), crate::red());

        window.dispatch_event(
            crate::MouseExitEvent {
                position: edge,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.hovered.set(false);
        window.refresh();
        window.draw(cx);
        assert_eq!(background(window), crate::black());

        // Re-entering hovers again.
        window.hovered.set(true);
        window.dispatch_event(
            MouseMoveEvent {
                position: edge,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.draw(cx);
        assert_eq!(background(window), crate::red());
    })
    .expect("update window");
}

#[crate::test]
fn mouse_exit_clears_a_hover_style_without_an_id(cx: &mut TestAppContext) {
    struct Controls;

    impl Render for Controls {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .size(px(40.))
                    .bg(crate::black())
                    .hover(|style| style.bg(crate::red())),
            )
        }
    }

    let window = cx.add_window(|_, _| Controls);
    let inside = point(px(10.), px(10.));
    let background = |cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, _| {
            window
                .rendered_frame
                .scene
                .quads
                .first()
                .expect("control quad")
                .background
                .solid
        })
        .unwrap()
    };

    cx.update_window(window.into(), |_, window, cx| {
        window.hovered.set(true);
        window.draw(cx);
        window.simulate_mouse_move(point(px(100.), px(100.)), cx);
    })
    .unwrap();
    assert_eq!(background(cx), crate::black());

    for _ in 0..2 {
        cx.update_window(window.into(), |_, window, cx| {
            window.hovered.set(true);
            window.simulate_mouse_move(inside, cx);
        })
        .unwrap();
        assert_eq!(background(cx), crate::red());

        cx.update_window(window.into(), |_, window, cx| {
            window.hovered.set(false);
            window.dispatch_event(
                crate::MouseExitEvent {
                    position: inside,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        assert_eq!(background(cx), crate::black());
    }
}

// gpui-kit#4072: the hover style clears when an overlay closes under a still pointer.
mod hover_style_after_overlay {
    use crate::prelude::FluentBuilder as _;
    use crate::{
        AnyWindowHandle, AppContext, Context, InteractiveElement, IntoElement, ParentElement,
        Pixels, Render, Styled, TestAppContext, Window, canvas, div, point, px,
    };
    use std::{cell::Cell, rc::Rc};

    struct HoverStyleOverlayTestView {
        overlay_open: bool,
        width: Rc<Cell<Pixels>>,
    }

    impl Render for HoverStyleOverlayTestView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let width = self.width.clone();
            div()
                .relative()
                .size_full()
                .child(
                    div()
                        .id("hover-style-row")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(10.))
                        .hover(|style| style.size(px(20.)))
                        .child(canvas(
                            move |bounds, _, _| width.set(bounds.size.width),
                            |_, _, _, _| {},
                        )),
                )
                .when(self.overlay_open, |root| {
                    root.child(div().absolute().top_0().left_0().size_full().occlude())
                })
        }
    }

    #[crate::test]
    fn hover_style_clears_after_overlay_closes_under_stationary_mouse(cx: &mut TestAppContext) {
        let width = Rc::new(Cell::new(px(0.)));
        let window = cx.add_window({
            let width = width.clone();
            move |_, _| HoverStyleOverlayTestView {
                overlay_open: true,
                width,
            }
        });
        let any_window = AnyWindowHandle::from(window);

        cx.update_window(any_window, |_, window, cx| {
            window.draw(cx);
            window.simulate_mouse_move(point(px(5.), px(5.)), cx);
        })
        .unwrap();
        assert_eq!(width.get(), px(10.));

        // The overlay closes with the pointer resting over the row: painted hovered, no mouse move.
        window
            .update(cx, |view, _, cx| {
                view.overlay_open = false;
                cx.notify();
            })
            .unwrap();
        cx.update_window(any_window, |_, window, cx| window.draw(cx))
            .unwrap();
        // Layout ran against the previous hit test; draw once more, as any later redraw would.
        window.update(cx, |_, window, _| window.refresh()).unwrap();
        cx.update_window(any_window, |_, window, cx| window.draw(cx))
            .unwrap();
        assert_eq!(width.get(), px(20.));

        // The first move already lands outside the row.
        cx.update_window(any_window, |_, window, cx| {
            window.simulate_mouse_move(point(px(50.), px(50.)), cx);
        })
        .unwrap();
        assert_eq!(width.get(), px(10.));

        // Entering and leaving again still works.
        cx.update_window(any_window, |_, window, cx| {
            window.simulate_mouse_move(point(px(5.), px(5.)), cx);
        })
        .unwrap();
        assert_eq!(width.get(), px(20.));
        cx.update_window(any_window, |_, window, cx| {
            window.simulate_mouse_move(point(px(50.), px(50.)), cx);
        })
        .unwrap();
        assert_eq!(width.get(), px(10.));
    }
}

// gpui-kit#3552: `group_hover` and `hover` styles clear when the pointer leaves
// the window straight from inside the group, with no mouse move outside it.
mod hover_style_after_window_exit {
    use crate::{
        AnyWindowHandle, AppContext, Context, InputEvent, InteractiveElement, IntoElement,
        MouseExitEvent, ParentElement, Pixels, Render, Styled, TestAppContext, Window, canvas, div,
        point, px,
    };
    use std::{cell::Cell, rc::Rc};

    struct GroupHoverView {
        group_width: Rc<Cell<Pixels>>,
        hover_width: Rc<Cell<Pixels>>,
    }

    impl Render for GroupHoverView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let group_width = self.group_width.clone();
            let hover_width = self.hover_width.clone();
            div().size_full().child(
                div()
                    .id("viewport")
                    .group("viewport")
                    .relative()
                    .size(px(50.))
                    .child(
                        div()
                            .id("group-target")
                            .absolute()
                            .size(px(10.))
                            .group_hover("viewport", |style| style.size(px(20.)))
                            .child(canvas(
                                move |bounds, _, _| group_width.set(bounds.size.width),
                                |_, _, _, _| {},
                            )),
                    )
                    .child(
                        div()
                            .id("hover-target")
                            .absolute()
                            .top(px(30.))
                            .size(px(10.))
                            .hover(|style| style.size(px(20.)))
                            .child(canvas(
                                move |bounds, _, _| hover_width.set(bounds.size.width),
                                |_, _, _, _| {},
                            )),
                    ),
            )
        }
    }

    #[crate::test]
    fn mouse_exit_clears_group_hover_and_hover(cx: &mut TestAppContext) {
        let group_width = Rc::new(Cell::new(px(0.)));
        let hover_width = Rc::new(Cell::new(px(0.)));
        let window = cx.add_window({
            let group_width = group_width.clone();
            let hover_width = hover_width.clone();
            move |_, _| GroupHoverView {
                group_width,
                hover_width,
            }
        });
        let window = AnyWindowHandle::from(window);
        let inside = point(px(5.), px(35.));

        // Each update ends with an effect flush, which redraws the window only when a view was
        // notified, like a platform frame would.
        cx.update_window(window, |_, window, cx| {
            window.hovered.set(true);
            window.simulate_mouse_move(point(px(90.), px(90.)), cx);
            window.draw(cx);
        })
        .unwrap();
        assert_eq!(group_width.get(), px(10.));
        assert_eq!(hover_width.get(), px(10.));

        cx.update_window(window, |_, window, cx| {
            window.simulate_mouse_move(inside, cx);
        })
        .unwrap();
        assert_eq!(group_width.get(), px(20.));
        assert_eq!(hover_width.get(), px(20.));

        // No refresh: the exit itself has to redraw the styles.
        cx.update_window(window, |_, window, cx| {
            window.hovered.set(false);
            window.dispatch_event(
                MouseExitEvent {
                    position: inside,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        assert_eq!(group_width.get(), px(10.));
        assert_eq!(hover_width.get(), px(10.));
    }
}

mod hover_text_color_after_layout_moves {
    use crate::{
        AnyWindowHandle, AppContext as _, Context, Entity, Hsla, InputEvent as _,
        InteractiveElement, IntoElement, KeyDownEvent, Keystroke, ParentElement, Render, Styled,
        TestAppContext, Window, blue, div, fast::tests::oracle::GlyphBoxTextSystem, point,
        prelude::FluentBuilder as _, px, red,
    };
    use std::sync::Arc;

    const SETTLE_LIMIT: usize = 10;

    struct Label {
        group: bool,
        shrinks: bool,
    }

    impl Render for Label {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let label = div().id("label").size_full().text_color(blue());
            let label = if self.group {
                label.group_hover("row", |style| style.text_color(red()))
            } else {
                label.hover(|style| style.text_color(red()))
            };
            div()
                .id("row")
                .size_full()
                .group("row")
                .when(self.shrinks, |row| row.hover(|style| style.w(px(10.))))
                .child(label.child("label"))
        }
    }

    struct Root {
        top: f32,
        label: Entity<Label>,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .absolute()
                    .top(px(self.top))
                    .size(px(40.))
                    .child(self.label.clone()),
            )
        }
    }

    fn settle(cx: &mut TestAppContext, window: AnyWindowHandle) -> (Hsla, usize) {
        cx.update_window(window, |_, window, cx| {
            let mut frames = 0;
            while frames < SETTLE_LIMIT {
                window.draw(cx);
                frames += 1;
                if window.retained_state.dirty_subtrees.is_empty() {
                    break;
                }
            }
            let sprites = &window.rendered_frame.scene.monochrome_sprites;
            assert!(!sprites.is_empty());
            (sprites[0].color, frames)
        })
        .unwrap()
    }

    #[test]
    fn text_follows_the_hover_when_layout_moves_it_under_a_still_pointer() {
        for group in [false, true] {
            let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(
                crate::NoopTextSystem,
            )));
            let window = cx.add_window(|_, cx| Root {
                top: 100.,
                label: cx.new(|_| Label {
                    group,
                    shrinks: false,
                }),
            });
            let any = AnyWindowHandle::from(window);
            settle(&mut cx, any);
            cx.update_window(any, |_, window, cx| {
                window.simulate_mouse_move(point(px(5.), px(5.)), cx);
            })
            .unwrap();
            assert_eq!(settle(&mut cx, any).0, blue());

            for (top, color) in [(0., red()), (100., blue()), (0., red())] {
                window
                    .update(&mut cx, |root, _, cx| {
                        root.top = top;
                        cx.notify();
                    })
                    .unwrap();
                let (painted, frames) = settle(&mut cx, any);
                assert_eq!(painted, color, "group: {group}, top: {top}");
                assert!(frames < SETTLE_LIMIT, "the correction settles");
            }
        }
    }

    #[test]
    fn a_parent_that_shrinks_away_from_a_still_pointer_stops_asking_for_frames() {
        for group in [false, true] {
            let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(
                crate::NoopTextSystem,
            )));
            let window = cx.add_window(|_, cx| Root {
                top: 0.,
                label: cx.new(|_| Label {
                    group,
                    shrinks: true,
                }),
            });
            let any = AnyWindowHandle::from(window);
            settle(&mut cx, any);
            cx.update_window(any, |_, window, cx| {
                window.simulate_mouse_move(point(px(30.), px(5.)), cx);
            })
            .unwrap();
            let (_, frames) = settle(&mut cx, any);
            assert!(frames < SETTLE_LIMIT, "group: {group}");
        }
    }

    #[test]
    fn a_later_layout_change_repaints_text_after_a_hover_ran_out_of_corrections() {
        for group in [false, true] {
            let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(
                crate::NoopTextSystem,
            )));
            let window = cx.add_window(|_, cx| Root {
                top: 100.,
                label: cx.new(|_| Label {
                    group,
                    shrinks: true,
                }),
            });
            let any = AnyWindowHandle::from(window);
            settle(&mut cx, any);
            cx.update_window(any, |_, window, cx| {
                window.simulate_mouse_move(point(px(30.), px(5.)), cx);
            })
            .unwrap();
            assert_eq!(settle(&mut cx, any).0, blue());

            let label = window
                .update(&mut cx, |root, _, cx| {
                    root.top = 0.;
                    cx.notify();
                    root.label.clone()
                })
                .unwrap();
            assert!(settle(&mut cx, any).1 < SETTLE_LIMIT, "group: {group}");

            cx.update(|cx| {
                label.update(cx, |label, cx| {
                    label.shrinks = false;
                    cx.notify();
                })
            });
            let (painted, frames) = settle(&mut cx, any);
            assert_eq!(painted, red(), "group: {group}");
            assert!(frames < SETTLE_LIMIT, "group: {group}");
        }
    }

    #[test]
    fn a_key_press_clears_hovered_text_in_one_frame_until_the_pointer_moves() {
        for group in [false, true] {
            let mut cx = TestAppContext::with_text_system(Arc::new(GlyphBoxTextSystem(
                crate::NoopTextSystem,
            )));
            let window = cx.add_window(|_, cx| Root {
                top: 0.,
                label: cx.new(|_| Label {
                    group,
                    shrinks: false,
                }),
            });
            let any = AnyWindowHandle::from(window);
            settle(&mut cx, any);
            cx.update_window(any, |_, window, cx| {
                window.simulate_mouse_move(point(px(5.), px(5.)), cx);
            })
            .unwrap();
            assert_eq!(settle(&mut cx, any).0, red(), "group: {group}");

            cx.update_window(any, |_, window, cx| {
                window.dispatch_event(
                    KeyDownEvent {
                        keystroke: Keystroke::parse("a").unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                let sprites = &window.rendered_frame.scene.monochrome_sprites;
                assert_eq!(sprites[0].color, blue(), "group: {group}");
                assert!(
                    window.retained_state.dirty_subtrees.is_empty(),
                    "group: {group}, no second frame is owed"
                );
            })
            .unwrap();
            assert_eq!(settle(&mut cx, any).0, blue(), "group: {group}");

            cx.update_window(any, |_, window, cx| {
                window.simulate_mouse_move(point(px(6.), px(5.)), cx);
            })
            .unwrap();
            assert_eq!(settle(&mut cx, any).0, red(), "group: {group}");
        }
    }
}

mod laid_out_by_last_hover {
    use crate::{
        AnyWindowHandle, AppContext as _, Bounds, Context, Entity, Hsla, InteractiveElement,
        IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, Window, black, blue,
        canvas, div, point, prelude::FluentBuilder as _, px, red,
    };
    use std::{cell::Cell, rc::Rc};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Style {
        Text,
        Size,
        ClippedBorder,
        GroupSize,
        GroupClip,
        PaintOnly,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Seen {
        color: Hsla,
        width: Pixels,
        mask: Bounds<Pixels>,
    }

    struct Row {
        style: Style,
        left: f32,
        seen: Rc<Cell<Seen>>,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let (style, seen) = (self.style, self.seen.clone());
            let row = div()
                .id("row")
                .relative()
                .left(px(self.left))
                .size(px(20.))
                .text_color(black());
            let row = match style {
                Style::Text => row.hover(|style| style.text_color(red())),
                Style::Size => row.hover(|style| style.size(px(30.))),
                Style::ClippedBorder => row
                    .overflow_hidden()
                    .border_4()
                    .hover(|style| style.border_color(red())),
                Style::GroupSize => row.group_hover("row", |style| style.size(px(30.))),
                Style::GroupClip => row
                    .border_4()
                    .group_hover("row", |style| style.overflow_hidden())
                    .hover(|style| style.border_color(red())),
                Style::PaintOnly => row
                    .border_4()
                    .hover(|style| style.bg(blue()).border_color(red()).rounded_md()),
            };
            let probe = canvas(
                move |bounds, window, _| {
                    seen.set(Seen {
                        color: window.text_style().color,
                        width: bounds.size.width,
                        mask: window.content_mask().bounds,
                    })
                },
                |_, _, _, _| {},
            );
            div()
                .group("row")
                .size(px(50.))
                .child(row.child(probe.size_full()))
        }
    }

    struct Root {
        row: Entity<Row>,
        overlay: bool,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .size_full()
                .child(self.row.clone())
                .when(self.overlay, |root| {
                    root.child(div().absolute().top_0().left_0().size_full().occlude())
                })
        }
    }

    struct Scene {
        window: AnyWindowHandle,
        root: Entity<Root>,
        seen: Rc<Cell<Seen>>,
        renders: Rc<Cell<usize>>,
    }

    impl Scene {
        fn new(style: Style, cx: &mut TestAppContext) -> Self {
            let seen = Rc::new(Cell::new(Seen::default()));
            let renders = Rc::new(Cell::new(0));
            let window = cx.add_window(|_, cx| Root {
                row: cx.new(|_| Row {
                    style,
                    left: 0.,
                    seen: seen.clone(),
                    renders: renders.clone(),
                }),
                overlay: false,
            });
            let scene = Scene {
                root: window.root(cx).unwrap(),
                window: window.into(),
                seen,
                renders,
            };
            scene.move_to(90., cx);
            scene
        }

        fn move_to(&self, position: f32, cx: &mut TestAppContext) {
            cx.update_window(self.window, |_, window, cx| {
                window.simulate_mouse_move(point(px(position), px(position)), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }

        fn cover(&self, cx: &mut TestAppContext) {
            self.root.update(cx, |root, cx| {
                root.overlay = true;
                cx.notify();
            });
            cx.run_until_parked();
        }

        fn draw(&self, cx: &mut TestAppContext) {
            self.root.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    }

    #[crate::test]
    fn a_hover_an_overlay_ends_leaves_no_trace_in_the_next_frame(cx: &mut TestAppContext) {
        let mut stale = Vec::new();
        for style in [
            Style::Text,
            Style::Size,
            Style::ClippedBorder,
            Style::GroupSize,
        ] {
            let scene = Scene::new(style, cx);
            let unhovered = scene.seen.get();
            scene.move_to(10., cx);
            scene.draw(cx);
            assert_ne!(scene.seen.get(), unhovered, "{style:?}");

            scene.cover(cx);
            scene.draw(cx);
            scene.draw(cx);
            if scene.seen.get() != unhovered {
                stale.push(style);
            }

            let renders = scene.renders.get();
            scene.draw(cx);
            assert_eq!(scene.renders.get(), renders, "{style:?}");
        }
        assert_eq!(stale, []);
    }

    #[crate::test]
    fn one_mouse_move_corrects_a_row_an_overlay_uncovered(cx: &mut TestAppContext) {
        let mut stale = Vec::new();
        for style in [Style::Size, Style::ClippedBorder, Style::GroupSize] {
            let scene = Scene::new(style, cx);
            scene.move_to(10., cx);
            scene.draw(cx);
            let hovered = scene.seen.get();
            scene.move_to(90., cx);
            scene.draw(cx);
            let unhovered = scene.seen.get();
            assert_ne!(unhovered, hovered, "{style:?}");

            scene.cover(cx);
            scene.move_to(10., cx);
            scene.root.update(cx, |root, cx| {
                root.overlay = false;
                root.row.update(cx, |_, cx| cx.notify());
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(scene.seen.get(), unhovered, "{style:?}");
            scene.move_to(11., cx);
            if scene.seen.get() != hovered {
                stale.push(style);
            }

            let renders = scene.renders.get();
            scene.move_to(12., cx);
            scene.move_to(13., cx);
            assert_eq!(scene.renders.get(), renders, "{style:?}");
        }
        assert_eq!(stale, []);
    }

    #[crate::test]
    fn a_border_a_group_hover_clips_to_is_corrected_when_the_row_moves_away(
        cx: &mut TestAppContext,
    ) {
        let scene = Scene::new(Style::GroupClip, cx);
        scene.move_to(10., cx);
        scene.draw(cx);
        let clip = |left: f32, top: f32, side: f32| {
            Bounds::new(point(px(left), px(top)), crate::size(px(side), px(side)))
        };
        assert_eq!(scene.seen.get().mask, clip(4., 4., 12.));

        scene.root.update(cx, |root, cx| {
            root.row.update(cx, |row, cx| {
                row.left = 25.;
                cx.notify();
            })
        });
        cx.run_until_parked();
        scene.draw(cx);
        scene.draw(cx);
        assert_eq!(scene.seen.get().mask, clip(25., 0., 20.));
    }

    #[crate::test]
    fn a_hover_that_only_paints_builds_no_extra_frame(cx: &mut TestAppContext) {
        let scene = Scene::new(Style::PaintOnly, cx);
        scene.move_to(10., cx);
        scene.cover(cx);
        scene.draw(cx);
        let renders = scene.renders.get();
        scene.draw(cx);
        assert_eq!(scene.renders.get(), renders);
    }
}
