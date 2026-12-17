use super::*;

pub(super) fn dots(c: &Chrome, side_room: f32, position: f32) -> AnyElement {
    let p = *c.p;
    let window_id = c.window.id.clone();
    let key = window_id.as_str().to_owned();
    let ids = c.state.profile_order.clone();
    let width = c.layout.sidebar_width;
    let saved: Vec<Option<String>> = ids
        .iter()
        .map(|id| {
            c.state
                .profile(id.as_str())
                .and_then(|profile| profile.switcher_icon().map(str::to_owned))
        })
        .collect();
    let pixel = 1.0 / crate::scale::current();
    let active = ids.iter().position(|id| *id == c.window.profile_id);
    let icons = switcher_icons(saved, active, width - 2.0 * side_room, pixel);
    let Some(widths) = fitted_cells(&icons, dots_row_room(width, side_room), pixel) else {
        with_footer(&key, |s| s.reorder = None);
        crate::sidebar::drag::with_drag(&key, |s| {
            s.profiles.dot = None;
        });
        crate::sidebar::profile_wheel::close(&key);
        return div().id("profile-switcher").into_any_element();
    };
    let row: f32 = widths.iter().sum();
    let now = crate::sidebar::motion_clock::now();
    let (reorder, hovered, pressed) = with_footer(&key, |s| {
        (s.reorder.clone(), s.hovered.clone(), s.pressed.clone())
    });
    let reordering = reorder.as_ref().is_some_and(|r| r.started);
    let tab_dragging = crate::sidebar::drag::live_drag(&key).is_some();
    let shifts = reorder.as_ref().filter(|r| r.started).and_then(|r| {
        let from = ids.iter().position(|id| *id == r.id)?;
        let to = dot_drag(&widths, from, r.shift).to;
        Some((from, dot_shifts(&widths, from, to), r.shift))
    });
    let offsets: Vec<f32> = with_footer(&key, |s| {
        ids.iter()
            .enumerate()
            .map(|(j, id)| match &shifts {
                Some((from, _, own)) if *from == j => {
                    s.tweens.remove(id);
                    *own
                }
                Some((_, targets, _)) => shifted(s, id, targets[j], now),
                None => shifted(s, id, 0.0, now),
            })
            .enumerate()
            .map(|(j, offset)| within_row(&widths, j, offset))
            .collect()
    });
    let left = if side_room > sidebar::INSET {
        dots_row_left_inset(width, row, side_room)
    } else {
        0.0
    };
    let wheel_up = crate::sidebar::profile_wheel::shown(&key, now);
    let wheel_dots = wheel_dots(c, &icons, &widths, &offsets, left, width, position);
    let commit = {
        let emit = c.emit.clone();
        let key = key.clone();
        let ids = ids.clone();
        let widths = widths.clone();
        move |window: &mut gpui::Window, cx: &mut gpui::App| {
            let done = with_footer(&key, |s| s.reorder.take());
            window.refresh();
            let Some(done) = done.filter(|d| d.started) else {
                return;
            };
            let Some(from) = ids.iter().position(|id| *id == done.id) else {
                return;
            };
            let to = dot_drag(&widths, from, done.shift).to;
            if from != to {
                with_footer(&key, |s| s.tweens.clear());
                ardia_telemetry::counts::count("profile_dot_reorders");
                emit.send(
                    Msg::Store(Action::ReorderProfiles {
                        order: moved_order(&ids, from, to),
                    }),
                    window,
                    cx,
                );
            }
            window.refresh();
        }
    };
    let commit_up = commit.clone();
    let drag_move = {
        let key = key.clone();
        let ids = ids.clone();
        let widths = widths.clone();
        move |event: &gpui::DragMoveEvent<DotPayload>,
              window: &mut gpui::Window,
              _: &mut gpui::App| {
            let x = crate::scale::points(event.event.position.x);
            with_footer(&key, |s| {
                let down = s.down_x;
                let Some(reorder) = s.reorder.as_mut() else {
                    return;
                };
                let dx = x - down;
                if !reorder.started && dx.abs() <= DOT_DRAG_START {
                    return;
                }
                reorder.started = true;
                if let Some(from) = ids.iter().position(|id| *id == reorder.id) {
                    let drag = dot_drag(&widths, from, dx);
                    reorder.shift = drag.shift;
                    reorder.to = drag.to;
                }
            });
            window.refresh();
        }
    };
    let cells = ids.iter().enumerate().filter_map(|(index, id)| {
        let profile = c.state.profile(id.as_str())?;
        let icon = icons.get(index).cloned().flatten();
        let levels = switcher_levels(icon.is_some());
        let is_hovered = hovered.as_ref().is_some_and(|(h, _)| h == id);
        let rest = if is_hovered {
            levels.hovered
        } else {
            levels.idle
        };
        let opacity = if wheel_up {
            0.0
        } else {
            levels.at(index as f32 - position, rest)
        };
        let cell = widths.get(index).copied().unwrap_or(0.0);
        let name = SharedString::from(profile.name.clone());
        let lifted = reorder.as_ref().is_some_and(|r| r.started && r.id == *id);
        let pressed_here = reorder.as_ref().is_some_and(|r| !r.started && r.id == *id);
        let held = crate::sidebar::drag_profiles::holding(&key, id);
        let dot_target = crate::sidebar::drag_profiles::DotTarget {
            window: window_id.clone(),
            profile: id.clone(),
            shown: c.window.profile_id.clone(),
            index,
            emit: c.emit.clone(),
        };
        let dot_drop = dot_target.clone();
        let show_tip =
            is_hovered && !wheel_up && !reordering && !tab_dragging && pressed.as_ref() != Some(id);
        let tip_key = hovered
            .as_ref()
            .map(|(_, at)| format!("dot-tip:{key}:{id}:{at:?}"))
            .unwrap_or_default();
        let hover_key = key.clone();
        let down_key = key.clone();
        let click_key = key.clone();
        let hover_id = id.clone();
        let down_id = id.clone();
        let click_id = id.clone();
        let emit = c.emit.clone();
        let window_for_click = window_id.clone();
        let has_icon = icon.is_some();
        Some(
            crate::primitives::controls::TabControl::action(
                SharedString::from(format!("profile-dot:{id}")),
                name.clone(),
                sidebar::SWITCHER_BAND_HEIGHT,
                0.,
            )
            .a11y_toggled(c.window.profile_id == *id)
            .relative()
            .flex_none()
            .left(px(offsets.get(index).copied().unwrap_or(0.0)))
            .when(lifted, |this| this.occlude())
            .w(px(cell))
            .justify_center()
            .debug_selector({
                let id = id.clone();
                move || format!("profile-dot:{id}")
            })
            .on_hover(move |hovered, window, _| {
                with_footer(&hover_key, |s| {
                    if *hovered {
                        s.hovered = Some((hover_id.clone(), crate::sidebar::motion_clock::now()));
                    } else if s.hovered.as_ref().is_some_and(|(h, _)| *h == hover_id) {
                        s.hovered = None;
                        s.pressed = None;
                    }
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                let x = crate::scale::points(event.position.x);
                with_footer(&down_key, |s| {
                    s.down_x = x;
                    s.reorder = Some(Reorder {
                        id: down_id.clone(),
                        started: false,
                        shift: 0.0,
                        to: 0,
                    });
                });
                window.refresh();
            })
            .on_drag(DotPayload, |_, _, _, cx| cx.new(|_| EmptyDrag))
            .on_drag_move::<crate::window::chrome::TabDrag>(move |event, window, cx| {
                dot_target.moved(event.bounds, event.event.position, window, cx)
            })
            .on_drop(move |drag: &crate::window::chrome::TabDrag, window, cx| {
                dot_drop.dropped(drag, window, cx)
            })
            .on_mouse_down(MouseButton::Right, {
                let emit = c.emit.clone();
                let id = id.clone();
                move |event, window, cx| {
                    cx.stop_propagation();
                    emit.send(
                        Msg::Menu(Some((MenuTarget::ProfileItem(id.clone()), event.position))),
                        window,
                        cx,
                    );
                }
            })
            .on_click(move |_, window, cx| {
                let started = with_footer(&click_key, |s| {
                    s.pressed = Some(click_id.clone());
                    s.reorder.take().is_some_and(|r| r.started)
                });
                if started {
                    return;
                }
                crate::press_telemetry::note_switcher_press(
                    window_for_click.as_str(),
                    click_id.as_str(),
                    has_icon,
                );
                page_to_profile(&window_for_click, &click_id, index, &emit, window, cx);
            })
            .when(show_tip, |this| {
                this.child(tooltip_above(c, name.clone(), cell, tip_key))
            })
            .when(lifted || held, |this| {
                this.child(crate::profiles::hold_plate(icon.is_some(), cell, &p))
            })
            .child(
                div()
                    .debug_selector(|| "profile-dot-mark".into())
                    .when(pressed_here, |this| {
                        this.scale(crate::primitives::tokens::press_scale::ICON)
                    })
                    .child(mark(
                        c.host.as_ref(),
                        icon.as_deref(),
                        cell,
                        p.mark,
                        opacity,
                    )),
            )
            .into_any_element(),
        )
    });
    div()
        .id("profile-switcher")
        .debug_selector(|| "profile-switcher".into())
        .w_full()
        .h(px(sidebar::FOOTER_HEIGHT))
        .child(crate::sidebar::profile_wheel::dots_probe(
            &key,
            switcher_band_top() + sidebar::SWITCHER_BAND_HEIGHT / 2.0,
        ))
        .flex()
        .flex_col()
        .items_center()
        .relative()
        .pl(px(left))
        .child(
            div()
                .id("profile-dots-band")
                .on_hover({
                    let key = key.clone();
                    move |over, window, _| {
                        crate::sidebar::profile_wheel::over_dots(&key, *over);
                        window.refresh();
                    }
                })
                .capture_any_mouse_down({
                    let key = key.clone();
                    move |_, _, _| crate::sidebar::profile_wheel::pressed_dots(&key)
                })
                .mt(px(switcher_band_top()))
                .h(px(sidebar::SWITCHER_BAND_HEIGHT))
                .flex()
                .flex_row()
                .on_drag_move(drag_move)
                .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                    commit_up(window, cx)
                })
                .on_mouse_up_out(MouseButton::Left, move |_, window, cx| commit(window, cx))
                .children(cells),
        )
        .children(crate::sidebar::profile_wheel::wheel(
            c,
            &ids,
            active.unwrap_or(0),
            &wheel_dots,
            width,
            if side_room > sidebar::INSET {
                side_room
            } else {
                0.0
            },
            !reordering && !tab_dragging,
            crate::sidebar::profile_wheel::Opens::Up,
            0.0,
        ))
        .into_any_element()
}

fn wheel_dots(
    c: &Chrome,
    icons: &[Option<String>],
    widths: &[f32],
    offsets: &[f32],
    left: f32,
    width: f32,
    position: f32,
) -> Vec<crate::sidebar::profile_wheel::Dot> {
    let row: f32 = widths.iter().sum();
    let y = switcher_band_top() + sidebar::SWITCHER_BAND_HEIGHT / 2.0;
    let mut x = left + (width - left - row) / 2.0;
    widths
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let icon = icons.get(index).is_some_and(Option::is_some);
            let levels = switcher_levels(icon);
            let dot = crate::sidebar::profile_wheel::Dot {
                x: x + cell / 2.0 + offsets.get(index).copied().unwrap_or(0.0),
                y,
                size: if icon { SWITCHER_ICON } else { dot_size(*cell) },
                color: c
                    .p
                    .mark
                    .opacity(levels.at(index as f32 - position, levels.idle)),
            };
            x += cell;
            dot
        })
        .collect()
}
