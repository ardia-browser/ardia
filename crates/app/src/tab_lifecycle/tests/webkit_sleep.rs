use super::*;
use state::model::PageEngine;
use state::tab_use::TabUse;

const HOUR: Millis = 60 * MINUTE_MS;

fn pages(count: usize) -> World {
    let world = World::without_worker(count);
    for id in world.app.store().snapshot().tabs.keys() {
        if id != &world.front && !world.hidden.contains(id) {
            world.app.unbind_tab(id);
        }
    }
    world
}

fn bind_webkit(world: &World, tab: &TabId) {
    world.app.unbind_tab(tab);
    world.app.dispatch_quietly(Action::SetEngine {
        tab: tab.clone(),
        engine: Some(PageEngine::Webkit),
    });
    let state = world.app.store().snapshot();
    let listed = &state.tabs[tab];
    assert!(listed.page.has_page());
    world.app.bridge.lock().webkit.stores.insert(
        tab.clone(),
        (
            state.engine_profile(&listed.profile_id),
            listed.is_incognito(),
        ),
    );
}

#[test]
fn the_only_hidden_page_sets_the_deadline_without_chromium() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = pages(1);
    world.unused_after("1h");
    let tab = &world.hidden[0];
    bind_webkit(&world, &world.front);
    bind_webkit(&world, tab);
    world.engine.quit().unwrap();
    let now = lifecycle_now();
    world.seen(tab, now);
    {
        let state = world.app.store().snapshot();
        let bridge = world.app.bridge.lock();
        assert!(AppCoordinator::has_hidden_awake_page(&bridge, &state));
        assert_eq!(
            AppCoordinator::earliest_unused_eligible_at(&bridge, &state, HOUR, now),
            Some(now + HOUR)
        );
    }
    assert!(world.app.sleep_unused_tabs(now + HOUR - 1).is_empty());
    assert_eq!(
        world.app.sleep_unused_tabs(now + HOUR),
        std::slice::from_ref(tab)
    );
    assert!(world.asleep(tab));
    assert!(!world.asleep(&world.front));
    assert!(!world.app.bridge.lock().webkit.stores.contains_key(tab));
    assert!(world.app.sleep_unused_tabs(now + 2 * HOUR).is_empty());
}

#[test]
fn memory_saver_counts_both_engines_and_sleeps_the_oldest_page() {
    let _scope = crate::control_scope::ControlScope::isolated();
    for chromium in [false, true] {
        let world = pages(8);
        let now = lifecycle_now() + 3 * HOUR;
        for (index, tab) in world.hidden.iter().enumerate() {
            if !chromium || index == 0 {
                bind_webkit(&world, tab);
            }
            world.seen(tab, now - 2 * HOUR + index as Millis);
        }
        if !chromium {
            bind_webkit(&world, &world.front);
            world.engine.quit().unwrap();
            world.app.bridge.lock().lifecycle.footprint.bytes = Some(8 << 30);
        }
        let state = world.app.store().snapshot();
        assert_eq!(
            AppCoordinator::awake_tab_count(&world.app.bridge.lock(), &state),
            9
        );
        world.app.sweep_if_due(&state, now, false);
        assert!(world.asleep(&world.hidden[0]));
        assert!(world.hidden[1..].iter().all(|tab| !world.asleep(tab)));
        assert!(!world.asleep(&world.front));
    }
}

#[test]
fn automatic_sleep_respects_every_combination_of_webkit_page_holds() {
    let _scope = crate::control_scope::ControlScope::isolated();
    for mask in 0..16 {
        let world = pages(1);
        let tab = &world.hidden[0];
        bind_webkit(&world, tab);
        if mask & 1 != 0 {
            world.app.webkit_typed_in(tab);
        }
        let mut in_use = TabUse::NONE;
        if mask & 2 != 0 {
            in_use |= TabUse::PICTURE_IN_PICTURE;
        }
        if mask & 4 != 0 {
            in_use |= TabUse::CAPTURING;
        }
        world.app.dispatch_quietly(Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                audible: Some(mask & 8 != 0),
                in_use: Some(in_use),
                ..Default::default()
            },
        });
        let now = lifecycle_now() + 6 * HOUR;
        world.seen(tab, now - 5 * HOUR);
        world.app.sleep_unused_tabs(now);
        assert_eq!(world.asleep(tab), mask == 0, "holds {mask}");
    }
}

#[test]
fn webkit_exceptions_and_private_pages_stay_awake_in_both_sweeps() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = pages(1);
    let window = world
        .app
        .dispatch_quietly(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: Some("https://private.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    let private = world
        .app
        .dispatch_quietly(Action::NewTab {
            window,
            tab: state::actions::NewTab {
                url: Some("https://private.example/other".into()),
                background: true,
                ..Default::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    let exception = &world.hidden[0];
    world.app.dispatch_quietly(Action::UpdateSettings {
        patch: state::settings::SettingsPatch::new()
            .set("keepActiveSites", vec!["hidden-0.example"]),
        from_sync: false,
    });
    let now = lifecycle_now() + 6 * HOUR;
    for tab in [exception, &private] {
        bind_webkit(&world, tab);
        world.seen(tab, now - 5 * HOUR);
    }
    let state = world.app.store().snapshot();
    assert!(state.tabs[&private].is_incognito());
    let awake = world.app.awake_engine_tabs(&state);
    let mut rules = sleep_rules(&state.settings, Some(&system(16))).unwrap();
    rules.tabs = 1;
    world.app.sweep(&state, &awake, &rules, now, None);
    assert!(world.app.sleep_unused_tabs(now).is_empty());
    assert!(!world.asleep(&private) && !world.asleep(exception));
}

fn live_connection(world: &World, tab: &TabId, frame: &str, open: bool) {
    world.app.on_webkit_message(
        tab,
        crate::webkit::services::PageMessage {
            kind: "liveConnection".into(),
            data: serde_json::json!({ "open": open }),
            frame: frame.into(),
            main_frame: frame == "main",
            origin: None,
            autofill: false,
            page_url: None,
        },
    );
}

#[test]
fn a_live_connection_in_any_frame_keeps_a_webkit_page_awake_until_every_one_ends() {
    let _scope = crate::control_scope::ControlScope::isolated();
    for unused in [false, true] {
        for leaves in [false, true] {
            let world = pages(1);
            let tab = &world.hidden[0];
            bind_webkit(&world, tab);
            let start = lifecycle_now() + 6 * HOUR;
            world.seen(tab, start - 5 * HOUR);
            let sweeps = std::cell::Cell::new(0);
            let sweep = || {
                let now = start + sweeps.replace(sweeps.get() + 1) * 2 * HOUR;
                if unused {
                    world.app.sleep_unused_tabs(now);
                } else {
                    let state = world.app.store().snapshot();
                    let awake = world.app.awake_engine_tabs(&state);
                    let mut rules = sleep_rules(&state.settings, Some(&system(16))).unwrap();
                    rules.tabs = 0;
                    world.app.sweep(&state, &awake, &rules, now, None);
                }
                world.asleep(tab)
            };
            live_connection(&world, tab, "main", true);
            live_connection(&world, tab, "embed", true);
            assert!(!sweep());
            live_connection(&world, tab, "main", false);
            assert!(!sweep(), "the embedded frame is still connected");
            if leaves {
                world.app.webkit_services_committed(tab);
            } else {
                live_connection(&world, tab, "embed", false);
            }
            assert!(sweep(), "unused {unused}, leaves {leaves}");
        }
    }
}

#[test]
fn every_connected_frame_counts_and_a_crash_ends_them_all() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = pages(1);
    let tab = &world.hidden[0];
    bind_webkit(&world, tab);
    let frames = crate::webkit::services::FRAMES_PER_TAB + 1;
    for frame in 0..frames {
        live_connection(&world, tab, &frame.to_string(), true);
    }
    for frame in 0..frames - 1 {
        live_connection(&world, tab, &frame.to_string(), false);
    }
    let kept = Err(SleepVeto::LiveConnection);
    assert_eq!(world.app.sleep_hidden_webkit(tab), kept);
    let state = world.app.store().snapshot();
    world.app.apply_webkit_crash(&state.tabs[tab]);
    assert_ne!(world.app.sleep_hidden_webkit(tab), kept);
}

#[test]
fn a_tab_moving_to_the_other_engine_is_left_alone_until_the_move_ends() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = pages(1);
    let tab = &world.hidden[0];
    bind_webkit(&world, tab);
    let sequence = || {
        let state = world.app.store().snapshot();
        state.tabs[tab].page.navigation_seq()
    };
    let before = sequence();
    world.app.hold_engine_switch_for_test(tab, true);
    assert_eq!(world.app.sleep_hidden_webkit(tab), Err(SleepVeto::Other));
    assert_eq!(
        sequence(),
        before,
        "the move still sees the page it started on"
    );
    world.app.hold_engine_switch_for_test(tab, false);
    assert_eq!(world.app.sleep_hidden_webkit(tab), Ok(()));
}
