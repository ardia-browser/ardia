use super::*;
use state::windows::Popover;

#[test]
fn selection_follows_surviving_rows() {
    for moving in [false, true] {
        for selected in 1..8 {
            for gone in 1..8 {
                let mut w = World::new();
                let source = w.open();
                let target = w.open();
                let rows = ["https://a.test", "https://b.test", "https://c.test"]
                    .map(|url| w.open_tab(&source, url));
                let subset = |mask: u8| {
                    (0..3)
                        .filter(|i| mask & (1 << i) != 0)
                        .map(|i| rows[i].clone())
                        .collect::<Vec<_>>()
                };
                w.act(Action::SelectTabs {
                    window: source.clone(),
                    tabs: subset(selected),
                });
                if moving {
                    for tab in subset(gone) {
                        w.act(Action::MoveTab {
                            tab,
                            window: target.clone(),
                            index: usize::MAX,
                        });
                    }
                } else {
                    w.act(Action::CloseTabs {
                        tabs: subset(gone),
                        last_closes_window: false,
                    });
                }
                check_invariants(&w.state);
                let chrome = &w.state.windows[&source].chrome;
                let kept = subset(selected & !gone);
                assert_eq!(chrome.selection, kept);
                assert_eq!(chrome.selection_anchor.as_ref(), kept.first());
            }
        }
    }
}

#[test]
fn pane_close_clears_stale_focus_cast_and_peek() {
    for active in 0..3 {
        for gone in 1u8..8 {
            for disposition in 0..4 {
                let mut w = World::new();
                let window = w.open();
                let tabs = ["https://a.test", "https://b.test", "https://c.test"]
                    .map(|url| w.open_tab(&window, url));
                w.act(split(&tabs));
                let source = tabs[active].clone();
                w.act(Action::ActivateTab {
                    tab: source.clone(),
                });
                let peek = w
                    .act(Action::OpenPeek {
                        window: window.clone(),
                        source: Some(source),
                        url: "https://peek.test".into(),
                    })
                    .tab
                    .unwrap();
                match disposition {
                    1 => {
                        w.act(Action::ClosePeek {
                            window: window.clone(),
                        });
                    }
                    2 => {
                        w.act(Action::PromotePeek {
                            window: window.clone(),
                        });
                    }
                    3 => {
                        w.act(Action::PromotePeekBehind {
                            window: window.clone(),
                        });
                    }
                    _ => {}
                }
                let shown = w.state.shown_page(window.as_str()).unwrap().id.clone();
                w.act(Action::SetPopover {
                    window: window.clone(),
                    popover: Some(Popover::Cast(shown.clone(), 17)),
                });
                let closing = (0..3)
                    .filter(|i| gone & (1 << i) != 0)
                    .map(|i| tabs[i].clone())
                    .collect();
                w.act(Action::CloseTabs {
                    tabs: closing,
                    last_closes_window: false,
                });
                check_invariants(&w.state);
                let chrome = &w.state.windows[&window].chrome;
                assert_eq!(
                    chrome.popover.is_some(),
                    w.state.tab_is_active_or_peek(window.as_str(), &shown)
                );
                let live = disposition == 0 && gone & (1 << active) == 0;
                assert_eq!(chrome.peek.is_some(), live);
                assert_eq!(w.state.tabs.contains_key(&peek), live || disposition >= 2);
                for split in w.state.splits.values() {
                    for (_, bounds) in split.pane_boxes() {
                        assert!(bounds.width > 0. && bounds.height > 0.);
                        assert!(bounds.x + bounds.width <= 1. && bounds.y + bounds.height <= 1.);
                    }
                }
            }
        }
    }
}

#[test]
fn little_promotion_reuses_matching_main_and_preserves_identity() {
    for present in 0u8..4 {
        for reverse in [false, true] {
            let mut w = World::new();
            let profiles = [w.default_profile(), w.create_profile("Work")];
            let mut expected = None;
            for i in [usize::from(reverse), usize::from(!reverse)] {
                if present & (1 << i) != 0 {
                    let id = w
                        .act(Action::OpenWindow {
                            kind: WindowKind::Main,
                            profile: Some(profiles[i].clone()),
                            url: None,
                            frame: None,
                        })
                        .window
                        .unwrap();
                    if i == 1 || expected.is_none() {
                        expected = Some(id);
                    }
                }
            }
            let little = w
                .act(Action::OpenWindow {
                    kind: WindowKind::LittleArdia,
                    profile: Some(profiles[1].clone()),
                    url: Some("https://little.test".into()),
                    frame: None,
                })
                .window
                .unwrap();
            let tab = w.active(&little);
            let target = w
                .act(Action::PromoteLittleArdia {
                    window: little.clone(),
                })
                .window
                .unwrap();
            if let Some(expected) = expected {
                assert_eq!(target, expected);
            }
            assert!(!w.state.windows.contains_key(&little));
            assert_eq!(w.state.windows[&target].kind, WindowKind::Main);
            assert_eq!(w.active(&target), tab);
            assert_eq!(w.state.tabs[&tab].profile_id, profiles[1]);
            check_invariants(&w.state);
        }
    }
}

#[test]
fn refused_group_drops_preserve_the_tree_and_rows() {
    for collapsed in 0..4 {
        let mut w = World::new();
        let window = w.open();
        let root = w.act(group(&w.order(&window), false)).group.unwrap();
        w.act(Action::NewNestedGroup {
            parent: root.clone(),
        });
        let child = w
            .state
            .groups
            .keys()
            .find(|id| **id != root)
            .unwrap()
            .clone();
        for (i, id) in [&root, &child].into_iter().enumerate() {
            w.act(Action::UpdateGroup {
                group: id.clone(),
                patch: state::actions::GroupPatch {
                    collapsed: Some(collapsed & (1 << i) != 0),
                    ..Default::default()
                },
            });
        }
        let before = w.state.clone();
        for (id, parent) in [(&root, &root), (&child, &child), (&root, &child)] {
            assert!(
                w.try_act(Action::MoveGroup {
                    group: id.clone(),
                    parent: Some(parent.clone()),
                    before: None,
                    pinned: false
                })
                .is_err()
            );
            assert_eq!(w.state.groups, before.groups);
            assert_eq!(
                w.state.windows[&window].tab_ids,
                before.windows[&window].tab_ids
            );
            check_invariants(&w.state);
        }
    }
}

#[test]
fn undo_clear_restores_every_pane_of_a_partially_pinned_split() {
    use state::splits::SplitSide;

    for pins in 1..=2 {
        for side in [
            SplitSide::Left,
            SplitSide::Right,
            SplitSide::Top,
            SplitSide::Bottom,
        ] {
            for swap in 0..3 {
                let mut w = World::new();
                let window = w.act(open(WindowKind::Main)).window.unwrap();
                let tabs = [
                    w.active(&window),
                    w.open_tab(&window, "https://b.test"),
                    w.open_tab(&window, "https://c.test"),
                ];
                for tab in &tabs[..pins] {
                    w.set_pin(tab, Some(TabPin::TILE));
                }
                w.act(split(&tabs[..2]));
                w.act(Action::DropIntoSplit {
                    tab: tabs[2].clone(),
                    anchor: tabs[0].clone(),
                    side,
                });
                if swap != 0 {
                    w.act(Action::SwapPanes {
                        a: tabs[0].clone(),
                        b: tabs[swap].clone(),
                    });
                }
                let front = w.open_tab(&window, "https://front.test");
                let view = w.state.split_of(tabs[0].as_str()).unwrap().clone();
                let order = w.order(&window);
                w.act(Action::ClearUnpinned {
                    window: window.clone(),
                });
                check_invariants(&w.state);
                for (i, tab) in tabs.iter().enumerate() {
                    assert_eq!(w.state.tabs.contains_key(tab), i < pins);
                }
                w.act(Action::UndoClear {
                    window: window.clone(),
                });
                check_invariants(&w.state);
                assert_eq!(w.active(&window), front);
                assert_eq!(w.order(&window), order);
                assert_eq!(
                    w.state.splits[&view.id], view,
                    "{pins} pins, {side:?}, swap {swap}"
                );
                reload(&w.state);
            }
        }
    }
}
