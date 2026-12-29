use super::{Action, Msg, WindowId};
use crate::sidebar::drag::SplitHalf;
use crate::sidebar::strip_drag::{SlotKind, StripSlot, StripSpot};

pub(super) fn local_commit(
    window_id: &WindowId,
    emit: &crate::msg::Emit,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> bool {
    let now = crate::sidebar::motion_clock::now();
    let Some(drop) = crate::sidebar::strip_drag::take_local_drop(window_id, now) else {
        return false;
    };
    let in_multi_split = drop.from_split.len() > 1;
    let is_move = matches!(drop.spot, StripSpot::Move(_) | StripSpot::InGroup { .. });
    if is_move && !drop.has_moved && !in_multi_split {
        window.refresh();
        return true;
    }
    match drop.spot {
        StripSpot::Move(to) => {
            if in_multi_split {
                emit.send(
                    Msg::Store(Action::RemoveFromSplit {
                        tab: drop.tab.clone(),
                    }),
                    window,
                    cx,
                );
            }
            let rest: Vec<&StripSlot> = drop
                .slots
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != drop.from)
                .map(|(_, s)| s)
                .collect();
            let before = rest
                .iter()
                .skip(to)
                .flat_map(|s| &s.tabs)
                .find(|t| *t != &drop.tab)
                .cloned();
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
        StripSpot::Group(target) => {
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
                    SlotKind::Split { lead, panes, .. } if lead == &target => Some(panes.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| vec![target.clone()]);
            if !tabs.contains(&drop.tab) {
                tabs.push(drop.tab.clone());
            }
            emit.send(
                Msg::DropTab {
                    tab: drop.tab,
                    before: Some(target),
                    group: None,
                    pin: Some(false),
                },
                window,
                cx,
            );
            emit.send(
                Msg::Store(Action::CreateGroup {
                    tabs,
                    name: String::new(),
                }),
                window,
                cx,
            );
        }
        StripSpot::InGroup { group, before } => {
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
                    before,
                    group: Some(group),
                    pin: Some(false),
                },
                window,
                cx,
            );
        }
        StripSpot::IntoGroup(group) => {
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
        StripSpot::Split(target, half) => {
            let split_slot = drop.slots.iter().find_map(|s| match &s.kind {
                SlotKind::Split {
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
                        SplitHalf::Left => panes.first().cloned(),
                        SplitHalf::Right => panes.last().cloned(),
                    };
                    if let Some(anchor) = anchor {
                        let side = match (half, stacked) {
                            (SplitHalf::Left, false) => ardia_state::splits::SplitSide::Left,
                            (SplitHalf::Right, false) => ardia_state::splits::SplitSide::Right,
                            (SplitHalf::Left, true) => ardia_state::splits::SplitSide::Top,
                            (SplitHalf::Right, true) => ardia_state::splits::SplitSide::Bottom,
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
                        SplitHalf::Left => ardia_state::splits::SplitSide::Left,
                        SplitHalf::Right => ardia_state::splits::SplitSide::Right,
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
