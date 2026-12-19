use super::*;

pub(crate) fn swipe_handler(
    c: &Chrome,
    width: f32,
    index: Option<usize>,
) -> impl Fn(&gpui::ScrollEvent, &mut Window, &mut App) + 'static {
    let emit = c.emit.clone();
    let window_id = c.window.id.clone();
    let order = c.state.profile_order.clone();
    let current = c.window.profile_id.clone();
    let index = index.filter(|_| {
        order.len() > 1 || crate::library::swipe_reachable(c.state, window_id.as_str())
    });
    let pane = crate::window::panes::redraw_here_keeping_parts();
    let leading = window_id.clone();
    let redraw = move |window: &mut Window, cx: &mut App| {
        if with_pager(leading.as_str(), |pager| {
            pager.has_lead() || pager.heading_leading()
        }) {
            window.refresh();
        } else {
            pane.run(window, cx);
        }
    };
    let state = std::sync::Arc::clone(c.state);
    move |event, window, cx| {
        let Some(index) = index else {
            return;
        };
        let now = crate::sidebar::motion_clock::now();
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                (crate::scale::points(delta.x), crate::scale::points(delta.y))
            }
            ScrollDelta::Lines(lines) => (lines.x, lines.y),
        };
        if log::log_enabled!(target: "ardia::pager", log::Level::Debug) {
            let state = with_pager(window_id.as_str(), |pager| pager.trace());
            log::debug!(
                target: "ardia::pager",
                "scroll gesture={:?} momentum={:?} touch={:?} time={:?} dx={dx:.2} dy={dy:.2} space={index} {state}",
                event.gesture_phase,
                event.momentum_phase,
                event.touch_phase,
                event.timestamp,
            );
        }
        if event.momentum_phase != gpui::ScrollPhase::None
            && event.gesture_phase == gpui::ScrollPhase::None
        {
            with_pager(window_id.as_str(), |pager| {
                if matches!(
                    event.momentum_phase,
                    gpui::ScrollPhase::Ended | gpui::ScrollPhase::Cancelled
                ) {
                    pager.momentum_ended();
                }
            });
            return;
        }
        let gesture = crate::sidebar::pager::gesture_phase(event, window_id.as_str());
        if gesture == Some(Phase::Prepare) {
            near_pages::warm_sections(&state, window_id.as_str(), &order, &current);
        }
        let wheel = gesture.is_none();
        let lines = matches!(event.delta, ScrollDelta::Lines(_));
        let was_open = with_pager(window_id.as_str(), |pager| pager.heading_leading());
        let target = match gesture {
            Some(phase) => {
                let (outcome, moving, shifted) = with_pager(window_id.as_str(), |pager| {
                    if phase == Phase::Started {
                        pager.began_on(event.gesture_phase == gpui::ScrollPhase::Began, index);
                    }
                    let before = pager.motion_mark();
                    let outcome =
                        pager.swipe_at(phase, dx, dy, width, order.len(), now, event.timestamp);
                    (outcome, pager.moving(), pager.motion_mark() != before)
                });
                if log::log_enabled!(target: "ardia::pager", log::Level::Debug) {
                    let state = with_pager(window_id.as_str(), |pager| pager.trace());
                    log::debug!(target: "ardia::pager", "swipe {phase:?} -> {:?} {state}", outcome.target);
                }
                if moving || outcome.target.is_some() {
                    crate::sidebar::hover_card::interrupt(window_id.as_str(), window, cx);
                    crate::sidebar::strip_hover::interrupt(window_id.as_str(), window);
                    crate::sidebar::row_look::clear_hovered(window_id.as_str());
                }
                if moving && shifted && phase != Phase::Cancelled {
                    window.begin_material_motion();
                }
                if (moving && shifted) || matches!(phase, Phase::Ended | Phase::Cancelled) {
                    redraw(window, cx);
                }
                outcome.target
            }
            None => {
                let step = with_pager(window_id.as_str(), |pager| {
                    let back = pager.step(-1, false, order.len());
                    let ahead = pager.step(1, false, order.len());
                    pager
                        .wheel(dx, dy, lines, now, |step| {
                            let action = if step < 0 { back } else { ahead };
                            action != StepAction::Stay
                        })
                        .map(|step| pager.step(step, false, order.len()))
                });
                match step {
                    Some(StepAction::Lead) => {
                        with_pager(window_id.as_str(), |pager| pager.open_library(now));
                        Some(PageTarget::Library)
                    }
                    Some(StepAction::Switch(target)) => Some(PageTarget::Profile(target)),
                    Some(StepAction::Stay) | None => None,
                }
            }
        };
        let target = match target {
            Some(PageTarget::Library) => {
                if !was_open {
                    ardia_telemetry::counts::count(crate::library::EntryCause::Swipe.count_name());
                    crate::primitives::haptics::space_switch_tick();
                }
                redraw(window, cx);
                return;
            }
            Some(PageTarget::Profile(target)) => target,
            None => return,
        };
        if was_open {
            if let Some(name) = crate::library::ExitCause::Swipe.count_name() {
                ardia_telemetry::counts::count(name);
            }
            if wheel && let Some(profile) = order.get(target) {
                with_pager(window_id.as_str(), |pager| {
                    pager.page_to(profile, target, now, true)
                });
            }
            redraw(window, cx);
        }
        if target == index {
            return;
        }
        let Some(profile) = order.get(target) else {
            return;
        };
        crate::sidebar::hover_card::interrupt(window_id.as_str(), window, cx);
        crate::sidebar::strip_hover::interrupt(window_id.as_str(), window);
        crate::sidebar::row_look::clear_hovered(window_id.as_str());
        if wheel && lines {
            ardia_telemetry::counts::count("profile_wheel_line_pages");
        }
        crate::press_telemetry::note_pager_switch(
            window_id.as_str(),
            profile.as_str(),
            match (wheel, lines) {
                (false, _) => crate::press_telemetry::SwitchVia::Swipe,
                (true, true) => crate::press_telemetry::SwitchVia::WheelLines,
                (true, false) => crate::press_telemetry::SwitchVia::WheelPixels,
            },
        );
        with_pager(window_id.as_str(), |pager| {
            if wheel {
                window.begin_material_motion();
                pager.page_to(profile, target, now, true);
            } else {
                pager.note_switch(profile);
            }
        });
        emit.send(
            Msg::Store(ardia_state::Action::SwitchProfile {
                window: window_id.clone(),
                profile: profile.clone(),
            }),
            window,
            cx,
        );
        window.request_redraw();
    }
}

pub(crate) type SwipeHandler = std::rc::Rc<dyn Fn(&gpui::ScrollEvent, &mut Window, &mut App)>;

pub(crate) fn stray_gestures(window_key: String, swipe: SwipeHandler) -> AnyElement {
    let redraw = crate::window::panes::redraw_here();
    div()
        .absolute()
        .inset_0()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let press_key = window_key.clone();
                    window.on_mouse_event(move |_: &gpui::MouseDownEvent, phase, window, cx| {
                        let now = crate::sidebar::motion_clock::now();
                        if phase.capture() && with_pager(&press_key, |pager| pager.release(now)) {
                            redraw.run(window, cx);
                        }
                    });
                    let window_key = window_key.clone();
                    let swipe = swipe.clone();
                    window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                        if !phase.bubble() || bounds.contains(&event.position) {
                            return;
                        }
                        let engaged = with_pager(&window_key, |pager| pager.engaged());
                        if engaged {
                            if crate::sidebar::pager::stray_phase(
                                event.gesture_phase,
                                event.touch_phase,
                            )
                            .is_none()
                            {
                                return;
                            }
                            let mut stray = event.clone();
                            if matches!(
                                stray.gesture_phase,
                                gpui::ScrollPhase::MayBegin | gpui::ScrollPhase::Began
                            ) {
                                stray.gesture_phase = gpui::ScrollPhase::Cancelled;
                            }
                            swipe(&stray, window, cx);
                        } else if event.gesture_phase == gpui::ScrollPhase::None
                            && matches!(
                                event.momentum_phase,
                                gpui::ScrollPhase::Ended | gpui::ScrollPhase::Cancelled
                            )
                        {
                            swipe(event, window, cx);
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}
