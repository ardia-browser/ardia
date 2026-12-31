use engine::EngineError;
use state::TabId;
use state::pin_share::live_page_of;

use super::engine_codes::{may_hold_unsaved_work, page_went_unchecked};
use crate::coordinator::AppCoordinator;

const LONGER_THAN_ANY_TAB_IS_HIDDEN_SECONDS: f64 = 10.0 * 365.0 * 24.0 * 60.0 * 60.0;

impl AppCoordinator {
    pub(crate) fn without_unsaved_work(&self, mut tabs: Vec<TabId>) -> Vec<TabId> {
        let state = self.store().snapshot();
        tabs.retain(|tab| self.webkit_page_holds(&live_page_of(&state, tab)).is_none());
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return tabs;
        };
        tabs.retain(|tab| {
            let page = live_page_of(&state, tab);
            let Some(engine_tab) = self.engine_tab(&page) else {
                return true;
            };
            let answer = engine.sleep_if_hidden(engine_tab, LONGER_THAN_ANY_TAB_IS_HIDDEN_SECONDS);
            let safe = match answer {
                Ok(kept_by) if may_hold_unsaved_work(&kept_by) => Ok(false),
                Ok(kept_by) if page_went_unchecked(&kept_by) => {
                    engine.tab_info(engine_tab).map(|info| info.discarded)
                }
                answer => answer.map(|_| true),
            };
            match safe {
                Ok(safe) => safe,
                Err(EngineError::UnknownTab(_)) => true,
                Err(problem) => {
                    log::debug!("{tab} isn't cleaned up, its page couldn't be checked: {problem}");
                    false
                }
            }
        });
        tabs
    }
}

#[cfg(test)]
mod tests {
    use state::model::PageKind;
    use state::settings::SettingsPatch;
    use state::tab_share::family_key;
    use state::windows::WindowKind;
    use state::{Action, TabId};

    use crate::tab_lifecycle::tests::World;

    #[test]
    fn remote_closes_keep_only_pages_with_work_and_recheck_after_a_leave_prompt() {
        let _scope = crate::control_scope::ControlScope::isolated();
        for folder in [false, true] {
            for leave in [false, true] {
                for edited_while_asking in [false, true] {
                    let world = World::new(8);
                    let app = &world.app;
                    let tabs = &world.hidden;
                    for (tab, code) in tabs.iter().zip([26, 27, 100, 102, -1]) {
                        world
                            .engine
                            .set_soft_keeps(world.engine_tab(tab), vec![code]);
                    }
                    app.webkit_typed_in(&tabs[5]);
                    let asking = world.engine_tab(&tabs[6]);
                    let other = world.engine_tab(&tabs[7]);
                    world.engine.set_soft_keeps(asking, vec![7, 101]);
                    world.engine.set_asks_before_leaving(asking, true).unwrap();
                    let action = if folder {
                        Action::CloseSyncedTabs { tabs: tabs.clone() }
                    } else {
                        Action::CloseTabsClosedElsewhere { tabs: tabs.clone() }
                    };
                    let settle = || {
                        for _ in 0..6 {
                            app.poll_parked();
                            world.pump();
                        }
                    };
                    app.dispatch_action(action).unwrap();
                    settle();
                    assert_eq!(world.engine.leave_prompts(), [asking]);
                    world.engine.emit(engine::EngineEvent::ActivationRequested {
                        tab: asking,
                        reason: "page".into(),
                        from_other_app: false,
                    });
                    settle();
                    let active = app.store().snapshot();
                    let prompted = &active.tabs[&tabs[6]];
                    assert_eq!(
                        active.active_tab(prompted.window_id.as_str()).unwrap().id,
                        prompted.id
                    );
                    if edited_while_asking {
                        world.engine.set_soft_keeps(other, vec![7, 26]);
                    }
                    assert!(world.engine.answer_leave_prompt(asking, leave));
                    settle();
                    let state = app.store().snapshot();
                    for (i, id) in tabs.iter().enumerate() {
                        let kept = i < 6 || (i == 6 && !leave) || (i == 7 && edited_while_asking);
                        assert_eq!(
                            state.tabs.contains_key(id),
                            kept,
                            "{folder} {leave} {edited_while_asking} {i}"
                        );
                        assert_eq!(
                            state
                                .closed
                                .tabs
                                .iter()
                                .any(|entry| entry.tab_id.as_ref() == Some(id)),
                            !kept
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_remote_close_keeps_the_source_of_a_peek_that_stays_and_still_closes_its_siblings() {
        let _scope = crate::control_scope::ControlScope::isolated();
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Peek {
            Clean,
            Typed,
            Response,
            Stays,
            Leaves,
        }
        for folder in [false, true] {
            for peek in [
                Peek::Clean,
                Peek::Typed,
                Peek::Response,
                Peek::Stays,
                Peek::Leaves,
            ] {
                let world = World::new(2);
                let app = &world.app;
                let [source, sibling] = &world.hidden[..] else {
                    unreachable!("two hidden tabs")
                };
                let window = app.store().snapshot().tabs[source].window_id.clone();
                app.dispatch_action(Action::ActivateTab {
                    tab: source.clone(),
                })
                .unwrap();
                world.pump();
                let opened = app
                    .dispatch_action(Action::OpenPeek {
                        window,
                        url: "https://peek.example/".into(),
                        source: Some(source.clone()),
                    })
                    .unwrap()
                    .tab
                    .unwrap();
                world.pump();
                app.reconcile();
                world.pump();
                let page = world.engine_tab(&opened);
                app.dispatch_action(Action::ActivateTab {
                    tab: world.front.clone(),
                })
                .unwrap();
                world.pump();
                match peek {
                    Peek::Clean => {}
                    Peek::Typed => world.engine.set_soft_keeps(page, vec![26]),
                    Peek::Response => world.engine.set_soft_keeps(page, vec![27]),
                    Peek::Stays | Peek::Leaves => {
                        world.engine.set_asks_before_leaving(page, true).unwrap();
                    }
                }
                let tabs = vec![source.clone(), sibling.clone()];
                app.dispatch_action(if folder {
                    Action::CloseSyncedTabs { tabs }
                } else {
                    Action::CloseTabsClosedElsewhere { tabs }
                })
                .unwrap();
                let settle = || {
                    for _ in 0..6 {
                        app.poll_parked();
                        world.pump();
                    }
                };
                settle();
                if matches!(peek, Peek::Stays | Peek::Leaves) {
                    assert_eq!(world.engine.leave_prompts(), [page]);
                    assert!(world.engine.answer_leave_prompt(page, peek == Peek::Leaves));
                    settle();
                }
                let kept = !matches!(peek, Peek::Clean | Peek::Leaves);
                let state = app.store().snapshot();
                assert_eq!(state.tabs.contains_key(source), kept, "{folder} {peek:?}");
                assert_eq!(state.tabs.contains_key(&opened), kept, "{folder} {peek:?}");
                assert!(!state.tabs.contains_key(sibling), "{folder} {peek:?}");
            }
        }
    }

    #[test]
    fn a_page_the_engine_could_not_check_is_kept() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(2);
        let [unchecked, ordinary] = [&world.hidden[0], &world.hidden[1]];
        for (tab, code) in [(unchecked, -1), (ordinary, 7)] {
            world
                .engine
                .set_soft_keeps(world.engine_tab(tab), vec![code]);
        }
        assert_eq!(
            world.app.without_unsaved_work(world.hidden.clone()),
            vec![ordinary.clone()]
        );
    }

    #[test]
    fn a_frozen_copy_of_a_shared_tab_asks_the_tab_that_has_the_page() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        let store = world.app.store();
        let holder = world.hidden[0].clone();
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set("shareTabsAcrossWindows", true),
            from_sync: false,
        });
        world.app.dispatch_quietly(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        });
        world.pump();
        let copy_of = |tab: &TabId| -> TabId {
            let state = store.snapshot();
            let family = family_key(&state.tabs[tab]);
            state
                .tabs
                .values()
                .find(|other| other.id != *tab && family_key(other) == family)
                .map(|other| other.id.clone())
                .expect("the other window lists it too")
        };
        let copy = copy_of(&holder);
        for tab in [copy.clone(), copy_of(&world.front)] {
            world.app.dispatch_quietly(Action::ActivateTab { tab });
            world.pump();
        }
        assert_eq!(
            store.snapshot().tabs[&copy].page.kind,
            PageKind::Frozen {
                holder: holder.clone()
            }
        );
        assert!(world.app.engine_tab(&copy).is_none());
        let before = store.snapshot();
        world
            .engine
            .set_soft_keeps(world.engine_tab(&holder), vec![7, 26]);
        world
            .app
            .dispatch_action(Action::CloseSyncedTabs {
                tabs: vec![copy.clone()],
            })
            .unwrap();
        let host = sync::host::SyncHost::new(
            store.clone(),
            Some(world.app.weak()),
            std::sync::Arc::default(),
        );
        host.dispatch(Action::CloseTabsClosedElsewhere {
            tabs: vec![copy.clone(), holder.clone()],
        })
        .unwrap();
        let kept = store.snapshot();
        assert!(kept.tabs.contains_key(&copy) && kept.tabs.contains_key(&holder));
        assert_eq!(kept.closed.tabs, before.closed.tabs);
        for (codes, closes) in [(vec![7, 26], false), (vec![100, 7], false), (vec![7], true)] {
            world
                .engine
                .set_soft_keeps(world.engine_tab(&holder), codes.clone());
            for tab in [&copy, &holder] {
                let left = world.app.without_unsaved_work(vec![tab.clone()]);
                let expected = if closes {
                    vec![tab.clone()]
                } else {
                    Vec::new()
                };
                assert_eq!(left, expected, "{codes:?}");
            }
        }
    }
}
