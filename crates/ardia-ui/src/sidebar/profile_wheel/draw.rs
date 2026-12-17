use super::*;

#[derive(Clone, Copy)]
struct Placed {
    slot: Slot,
    at: (f32, f32),
    base: f32,
    look: (f32, f32),
    size: f32,
    pivot: (f32, f32),
    t: f32,
}

struct Magnify {
    child: AnyElement,
    scale: f32,
    pivot: (f32, f32),
}

impl Element for Magnify {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) -> (gpui::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _: &mut (),
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) {
        let origin = self.origin(bounds);
        let child = &mut self.child;
        window.with_scale(origin, self.scale, |window| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) {
        let origin = self.origin(bounds);
        let child = &mut self.child;
        window.with_scale(origin, self.scale, |window| child.paint(window, cx));
    }
}

impl Magnify {
    fn origin(&self, bounds: gpui::Bounds<gpui::Pixels>) -> gpui::Point<gpui::Pixels> {
        let center = bounds.center();
        point(center.x + px(self.pivot.0), center.y + px(self.pivot.1))
    }
}

pub fn wheel(
    c: &Chrome,
    ids: &[ProfileId],
    active: usize,
    dots: &[Dot],
    width: f32,
    keep_left: f32,
    allowed: bool,
    opens: Opens,
    floor: f32,
) -> Option<AnyElement> {
    let key = c.window.id.as_str().to_owned();
    let now = motion_clock::now();
    let count = ids.len().min(dots.len());
    let side = match opens {
        Opens::Up => side_slots(width),
        Opens::Corner => CORNER_SIDE,
    };
    let (open, reveal, swell, scroll, hot, label, held) = with_wheel(&key, |w| {
        w.settle(count, side, active, allowed && count >= 2, now);
        (
            w.open,
            w.reveal.iter().map(|g| g.value(now)).collect::<Vec<_>>(),
            w.swell.iter().map(|g| g.value(now)).collect::<Vec<_>>(),
            w.scroll.value(now),
            w.hot,
            w.label.value(now),
            w.held.is_some(),
        )
    });
    if count < 2 || !(open || reveal.iter().any(|t| *t > 0.001)) {
        return None;
    }
    let center = arc_center((dots[0].x + dots[count - 1].x) / 2.0, width, opens);
    let dot_y = dots[0].y;
    let (hub, reach_out) = match opens {
        Opens::Up => ((center, dot_y - TOP_LIFT + RADIUS), RADIUS),
        Opens::Corner => ((center, dot_y), CORNER_RADIUS),
    };
    let faces = faces(c, ids);
    let dark = c.p.dark;
    let quiet = crate::sidebar::row_look::quiet(c);
    let glassy = c.look.glass && !quiet;
    let ink = crate::sidebar::pinned_grid::tile_ink_of(
        c.p,
        &crate::sidebar::row_look::tokens_of(c),
        quiet,
    );
    let placed: Vec<Placed> = (0..count)
        .map(|i| {
            let s = tunneled(
                arc_slot(i as f32 - scroll, center, dot_y, side, opens),
                floor,
                opens,
            );
            let t = reveal[i];
            let at = curve((dots[i].x, dots[i].y), (s.x, s.y), t);
            let base = lerp(dots[i].size, TILE * s.scale, t);
            let rise = swell[i] / SWELL;
            let (dx, dy) = ((s.x - hub.0) / reach_out, (s.y - hub.1) / reach_out);
            Placed {
                slot: s,
                at,
                base,
                look: (at.0 + dx * LIFT * rise, at.1 + dy * LIFT * rise),
                size: base * (1.0 + swell[i]),
                pivot: (
                    -dx * base * LIFT / (SWELL * TILE),
                    -dy * base * LIFT / (SWELL * TILE),
                ),
                t,
            }
        })
        .collect();
    let seen = placed
        .iter()
        .filter(|p| p.slot.opacity * p.t > 0.1)
        .map(|p| (p.look, p.size));
    let (mut x0, mut x1, mut top, mut low) = (
        dots[0].x - TILE / 2.0,
        dots[count - 1].x + TILE / 2.0,
        dot_y - TILE,
        dot_y + TILE / 2.0,
    );
    for (at, size) in seen {
        x0 = x0.min(at.0 - size / 2.0);
        x1 = x1.max(at.0 + size / 2.0);
        top = top.min(at.1 - size / 2.0);
        low = low.max(at.1 + size / 2.0);
    }
    let x0 = (x0 - PAD).max(keep_left);
    let x1 = (x1 + PAD).min(width);
    let (y0, bottom) = match opens {
        Opens::Up => (
            top - LABEL_ROOM,
            ardia_theme::layout::sidebar::FOOTER_HEIGHT,
        ),
        Opens::Corner => (top, low + LABEL_ROOM),
    };
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| {
        (*b as f32 - scroll)
            .abs()
            .total_cmp(&(*a as f32 - scroll).abs())
    });
    let tiles = order.into_iter().map(|i| {
        let Placed {
            slot: s,
            at,
            base,
            pivot,
            t,
            ..
        } = placed[i];
        let size = base;
        let face = &faces[i];
        let corner = lerp(size / 2.0, radius::control() * size / TILE, t);
        let haze = s.haze * t;
        let lit = hot == Some(i);
        let surface = if face.painted() {
            let fill = if lit {
                blend(face.ring, c.p.text, LIT_LIFT)
            } else {
                face.ring
            };
            div()
                .absolute()
                .inset_0()
                .rounded(px(corner))
                .bg(fill)
                .when_some(ink.stroke, |this, stroke| {
                    this.border(px(crate::primitives::tokens::HAIRLINE))
                        .border_color(stroke)
                })
        } else if glassy {
            let state = if lit {
                GlassState::Lit
            } else {
                GlassState::Rest
            };
            let tint = control_glass_tint_of(
                c.look.theme.roles.pinned_resting,
                face.swatch,
                state,
                PROFILE_TINT,
            );
            surface_glass(
                tint.with_alpha(tint.a * CONTROL_GLASS_STRENGTH),
                dark,
                corner,
            )
        } else {
            let wash = if lit { ink.hover } else { ink.rest };
            div()
                .absolute()
                .inset_0()
                .rounded(px(corner))
                .bg(blend(
                    wash,
                    face.ring.opacity(wash.a.max(0.5)),
                    PROFILE_TINT * 0.5,
                ))
                .when_some(ink.stroke, |this, stroke| {
                    this.border(px(crate::primitives::tokens::HAIRLINE))
                        .border_color(stroke)
                })
        };
        let mut shadows = Vec::new();
        if lit {
            shadows.push(BoxShadow {
                color: gpui::black().opacity(if dark { 0.35 } else { 0.14 } * t),
                offset: point(px(0.), px(4.0 * t)),
                blur_radius: px(10.0 * t),
                spread_radius: px(0.),
                inset: false,
            });
        }
        let letter = ((t - 0.45) / 0.55).clamp(0.0, 1.0);
        let key = key.clone();
        let picture = div()
            .absolute()
            .inset_0()
            .rounded(px(corner))
            .bg(dots[i].color.opacity(1.0 - t))
            .opacity(lerp(1.0, s.opacity, (t / 0.35).clamp(0.0, 1.0)))
            .shadow(shadows)
            .shadow_outside_only()
            .child(div().absolute().inset_0().opacity(t).child(surface))
            .when(i == active, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(size / 2.0 - ACTIVE_DOT / 2.0))
                        .bottom(px(-ACTIVE_DOT - space::XXS))
                        .size(px(ACTIVE_DOT))
                        .rounded_full()
                        .bg(c.p.text.opacity(0.85 * t)),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(letter)
                    .child(face.glyph(c, size, c.p.text)),
            );
        let tile = div()
            .id(SharedString::from(format!("profile-wheel:{}", face.id)))
            .debug_selector(move || format!("profile-wheel-tile-{i}"))
            .absolute()
            .left(px(at.0 - x0 - base / 2.0))
            .top(px(at.1 - y0 - base / 2.0))
            .size(px(base))
            .when(opens == Opens::Corner, |this| {
                this.children(top::holes(
                    base,
                    pivot,
                    1.0 + swell[i],
                    corner,
                    i == active,
                    s.opacity * t,
                ))
            })
            .child(crate::primitives::edge_fade::uniform_blur(
                Magnify {
                    child: picture.into_any_element(),
                    scale: 1.0 + swell[i],
                    pivot,
                },
                PEEK_BLUR * haze.powf(BLUR_LEAD),
            ));
        if !open || s.opacity < REACHABLE {
            return tile.into_any_element();
        }
        let hover_key = key.clone();
        let emit = c.emit.clone();
        let menu = c.emit.clone();
        let window_id = c.window.id.clone();
        let id = face.id.clone();
        let menu_id = face.id.clone();
        tile.a11y_button(face.name.clone())
            .cursor_pointer()
            .on_hover(move |over, window, _| {
                with_wheel(&hover_key, |w| {
                    let now = motion_clock::now();
                    if *over {
                        w.under = Some(i);
                    } else if w.under == Some(i) {
                        w.under = None;
                    }
                    w.follow_pointer(now);
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                with_wheel(&key, |w| {
                    w.dots = DotsPointer::Away;
                    w.over_panel = false;
                    w.want = Some((false, motion_clock::now()));
                });
                crate::sidebar::footer::page_to_profile(&window_id, &id, i, &emit, window, cx);
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                menu.send(
                    Msg::Menu(Some((
                        MenuTarget::ProfileItem(menu_id.clone()),
                        event.position,
                    ))),
                    window,
                    cx,
                );
            })
            .into_any_element()
    });
    let tag = hot
        .filter(|&h| open && label > 0.01 && placed[h].slot.opacity >= REACHABLE)
        .map(|h| {
            let Placed { look: at, size, .. } = placed[h];
            let gap = 6.0 - (1.0 - label) * 4.0;
            let plate =
                crate::primitives::controls::tooltip_above_plate_raw(faces[h].name.clone(), &c.p);
            match opens {
                Opens::Up => div()
                    .absolute()
                    .left(px(0.0))
                    .bottom(px(bottom - (at.1 - size / 2.0) + gap))
                    .opacity(label)
                    .child(fence::fenced(
                        plate
                            .debug_selector(|| "profile-wheel-label".into())
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .max_w(px(width - 2.0 * EDGE_GAP)),
                        at.0 - x0,
                        EDGE_GAP - x0,
                        width - EDGE_GAP - x0,
                    )),
                Opens::Corner => {
                    let tag = div()
                        .debug_selector(|| "profile-wheel-label".into())
                        .absolute()
                        .left(px(at.0 - x0 - top::TAG_WIDTH / 2.0))
                        .w(px(top::TAG_WIDTH))
                        .flex()
                        .justify_center()
                        .opacity(label);
                    let out = ((at.0 - hub.0) / reach_out, (at.1 - hub.1) / reach_out);
                    top::outward_tag(tag, out, at, size / 2.0 + gap, (x0, y0)).child(top::holed(
                        plate
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .max_w(px(top::TAG_WIDTH)),
                    ))
                }
            }
        });
    let hover_key = key.clone();
    let spin_key = key.clone();
    let root = div()
        .id("profile-wheel")
        .debug_selector(|| "profile-wheel".into())
        .w(px((x1 - x0).max(0.0)))
        .h(px(bottom - y0))
        .when(open, |this| {
            this.occlude()
                .on_hover(move |over, window, _| {
                    with_wheel(&hover_key, |w| {
                        w.over_panel = *over;
                        w.aim(motion_clock::now());
                    });
                    window.refresh();
                })
                .on_scroll(move |event, window, cx| {
                    cx.stop_propagation();
                    let lines = matches!(event.delta, gpui::ScrollDelta::Lines(_));
                    let delta = event.delta.pixel_delta(px(LINE));
                    let along = if delta.x.abs() > delta.y.abs() {
                        delta.x
                    } else {
                        delta.y
                    };
                    let moved = -crate::scale::points(along);
                    with_wheel(&spin_key, |w| w.spin(moved, lines, motion_clock::now()));
                    window.refresh();
                })
        })
        .children(tiles)
        .children(tag);
    Some(match opens {
        Opens::Up if held => root.absolute().left(px(x0)).top(px(y0)).into_any_element(),
        Opens::Up => deferred(root.absolute().left(px(x0)).top(px(y0)))
            .with_priority(1)
            .into_any_element(),
        Opens::Corner => top::place(root, &key, x0, y0, held),
    })
}

pub fn veiled(c: &Chrome, column: impl IntoElement) -> AnyElement {
    let key = c.window.id.as_str();
    crate::primitives::edge_fade::radial_blur(
        column,
        ardia_theme::layout::sidebar::FOOTER_HEIGHT / 2.0,
        VEIL_REACH,
        veil(key, motion_clock::now()) * VEIL_BLUR,
    )
    .centered_at(veil_center(key))
    .into_any_element()
}
