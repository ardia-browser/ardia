use super::*;
use crate::sidebar::drag_motion::tab_drop::{TabDropZone, TabDropZones};
use crate::sidebar::strip_drag::StripTabDrop;
use crate::sidebar::tab_row::{tab_drop_folder, tab_drop_split};

pub(super) fn strip_tab_drop_preview(
    c: &Chrome,
    target: &Tab,
    width: f32,
    drop: &StripTabDrop,
    active: bool,
) -> gpui::Div {
    let open = drop.zone == Some(TabDropZone::Group);
    let half = match drop.zone {
        Some(TabDropZone::Split(half)) => Some(half),
        _ => None,
    };
    let panes = half.is_some() || drop.panel.is_some();
    let dragged = strip_drag::local_dragged(&c.window.id);
    div()
        .debug_selector(|| "strip-tab-drop-preview".into())
        .relative()
        .w(px(width))
        .h(px(ITEM_HEIGHT))
        .rounded(px(tab_radius()))
        .when(drop.panel.is_some(), |d| d.bg(c.p.panel))
        .when(panes && !active && drop.panel.is_none(), |d| {
            d.bg(c.p.tab_hover)
        })
        .flex()
        .items_center()
        .pl(px(CHIP_PAD_LEFT))
        .pr(px(CHIP_PAD_RIGHT))
        .gap(px(CHIP_LABEL_GAP))
        .child(tab_drop_folder(c, target, open))
        .when(panes, |d| {
            d.child(tab_drop_split(
                c,
                target,
                dragged.as_ref(),
                half,
                TabDropZones::for_strip(width),
                ITEM_HEIGHT,
                strip_drag::tab_drop_split_slide(&c.window.id),
            ))
        })
        .when(!panes, |d| {
            d.child(div().flex_1().min_w_0().child(fade_label(
                tab_title(target),
                c.p.text_tab,
                c.points(type_size::small()),
            )))
        })
}

pub(super) fn compact_tab_drop_preview(c: &Chrome) -> Option<AnyElement> {
    let drop = strip_drag::tab_drop_preview(&c.window.id)?;
    let bounds = drop.panel?;
    let target = c.state.tab(drop.tab.as_str())?;
    let emit = c.emit.clone();
    let window = c.window.id.clone();
    let preview = strip_tab_drop_preview(c, target, bounds.w, &drop, false)
        .id("strip-compact-drop-target")
        .debug_selector(|| "strip-compact-drop-target".into())
        .occlude()
        .on_drop(move |_: &TabDrag, w, cx| {
            local_commit(&window, &emit, w, cx);
        });
    Some(
        gpui::deferred(
            gpui::anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(bounds.x), px(bounds.y)))
                .child(preview),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

pub(super) fn local_commit(
    window_id: &WindowId,
    emit: &crate::msg::Emit,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> bool {
    let now = crate::sidebar::motion_clock::now();
    let pointer = crate::scale::logical_point(window.mouse_position());
    let Some(drop) = strip_drag::take_local_drop(window_id, now, Some(pointer)) else {
        return false;
    };
    let in_multi_split = drop.from_split.len() > 1;
    match drop.spot {
        crate::sidebar::strip_drag::StripSpot::Move(to) => {
            if drop.from == Some(to) && !in_multi_split {
                window.refresh();
                return true;
            }
            if in_multi_split {
                emit.send(
                    Msg::Store(Action::RemoveFromSplit {
                        tab: drop.tab.clone(),
                    }),
                    window,
                    cx,
                );
            }
            let rest: Vec<&crate::sidebar::strip_drag::StripSlot> = drop
                .slots
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != drop.from)
                .map(|(_, s)| s)
                .collect();
            let before = rest
                .get(to)
                .and_then(|s| s.tabs.iter().find(|t| *t != &drop.tab).cloned());
            emit.send(
                Msg::DropTab {
                    tab: drop.tab.clone(),
                    before: None,
                    group: None,
                    pin: Some(false),
                },
                window,
                cx,
            );
            emit.send(
                Msg::Store(Action::MoveTabs {
                    tabs: vec![drop.tab],
                    window: window_id.clone(),
                    before,
                }),
                window,
                cx,
            );
        }
        crate::sidebar::strip_drag::StripSpot::Group(target) => {
            if in_multi_split && !drop.from_split.contains(&target) {
                emit.send(
                    Msg::Store(Action::RemoveFromSplit {
                        tab: drop.tab.clone(),
                    }),
                    window,
                    cx,
                );
            }
            let mut tabs = drop
                .slots
                .iter()
                .find_map(|s| match &s.kind {
                    crate::sidebar::strip_drag::SlotKind::Split { lead, panes, .. }
                        if lead == &target =>
                    {
                        Some(panes.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| vec![target.clone()]);
            if !tabs.contains(&drop.tab) {
                tabs.push(drop.tab.clone());
            }
            let before = if drop.spatial {
                drop.slots
                    .iter()
                    .skip_while(|slot| !slot.tabs.contains(&target))
                    .skip(1)
                    .flat_map(|slot| &slot.tabs)
                    .find(|tab| *tab != &drop.tab)
                    .cloned()
            } else {
                Some(target)
            };
            let place = if drop.spatial {
                Msg::Store(Action::MoveTabs {
                    tabs: vec![drop.tab],
                    window: window_id.clone(),
                    before,
                })
            } else {
                Msg::DropTab {
                    tab: drop.tab,
                    before,
                    group: None,
                    pin: Some(false),
                }
            };
            emit.send(place, window, cx);
            emit.send(
                Msg::Store(Action::CreateGroup {
                    tabs,
                    name: String::new(),
                }),
                window,
                cx,
            );
        }
        crate::sidebar::strip_drag::StripSpot::IntoGroup(group) => {
            if in_multi_split {
                emit.send(
                    Msg::Store(Action::RemoveFromSplit {
                        tab: drop.tab.clone(),
                    }),
                    window,
                    cx,
                );
            }
            emit.send(
                Msg::DropTab {
                    tab: drop.tab,
                    before: None,
                    group: Some(group),
                    pin: Some(false),
                },
                window,
                cx,
            );
        }
        crate::sidebar::strip_drag::StripSpot::Split(target, half) => {
            let split_slot = drop.slots.iter().find_map(|s| match &s.kind {
                crate::sidebar::strip_drag::SlotKind::Split {
                    lead,
                    panes,
                    full,
                    stacked,
                } if lead == &target => Some((panes.clone(), *full, *stacked)),
                _ => None,
            });
            match split_slot {
                Some((_, true, _)) => {
                    emit.send(
                        Msg::Store(crate::content::split_view::maxed_out_toast(window_id)),
                        window,
                        cx,
                    );
                }
                Some((panes, false, stacked)) => {
                    let anchor = match half {
                        crate::sidebar::drag::SplitHalf::Left => panes.first().cloned(),
                        crate::sidebar::drag::SplitHalf::Right => panes.last().cloned(),
                    };
                    if let Some(anchor) = anchor {
                        let side = match (half, stacked) {
                            (crate::sidebar::drag::SplitHalf::Left, false) => {
                                ardia_state::splits::SplitSide::Left
                            }
                            (crate::sidebar::drag::SplitHalf::Right, false) => {
                                ardia_state::splits::SplitSide::Right
                            }
                            (crate::sidebar::drag::SplitHalf::Left, true) => {
                                ardia_state::splits::SplitSide::Top
                            }
                            (crate::sidebar::drag::SplitHalf::Right, true) => {
                                ardia_state::splits::SplitSide::Bottom
                            }
                        };
                        emit.send(
                            Msg::Store(Action::DropIntoSplit {
                                tab: drop.tab,
                                anchor,
                                side,
                            }),
                            window,
                            cx,
                        );
                    }
                }
                None => {
                    let side = match half {
                        crate::sidebar::drag::SplitHalf::Left => {
                            ardia_state::splits::SplitSide::Left
                        }
                        crate::sidebar::drag::SplitHalf::Right => {
                            ardia_state::splits::SplitSide::Right
                        }
                    };
                    emit.send(
                        Msg::Store(Action::DropIntoSplit {
                            tab: drop.tab,
                            anchor: target,
                            side,
                        }),
                        window,
                        cx,
                    );
                }
            }
        }
    }
    window.refresh();
    true
}
