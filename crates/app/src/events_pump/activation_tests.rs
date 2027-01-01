use engine::{BrowserEngine, EXTENSION_ACTIVATION, EngineEvent};
use serde_json::json;
use state::Action;
use state::windows::WindowKind;

use crate::coordinator::{LeaveState, ShellEffect};
use crate::tab_lifecycle::tests::World;

#[test]
fn background_cli_activation_matrix() {
    let _scope = crate::control_scope::ControlScope::isolated();
    for bits in 0..64 {
        let owned = bits & 1 != 0;
        let shown = bits & 2 != 0;
        let selected = bits & 4 != 0;
        let focused = bits & 8 != 0;
        let split = bits & 16 != 0;
        let peek = bits & 32 != 0;
        let world = World::new(1);
        let app = &world.app;
        let window = app.focused_window().unwrap();
        let other = app
            .dispatch_action(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let tab = &world.hidden[0];
        let page = world.engine_tab(tab);
        let chrome = world.engine.tab_info(page).unwrap().tab_id;
        world
            .engine
            .set_service_handler("ac_cli_owns_tab", move |_, args| {
                assert_eq!(args["tab"], chrome);
                Ok(json!({"owned":owned, "shown":shown}))
            });
        if split {
            app.dispatch_quietly(Action::SplitTabs {
                tabs: vec![world.front.clone(), tab.clone()],
                orientation: state::model::Orientation::Horizontal,
            });
        }
        let start = if selected { tab } else { &world.front };
        let front = if focused { &window } else { &other };
        for reason in [
            "page",
            "window",
            "focus",
            "cli",
            "pictureInPicture",
            EXTENSION_ACTIVATION,
        ] {
            for leave in [
                None,
                Some(LeaveState::Asking),
                Some(LeaveState::Prompting),
                Some(LeaveState::Confirmed),
                Some(LeaveState::Agreed { document: 1 }),
            ] {
                app.dispatch_quietly(Action::ActivateTab { tab: start.clone() });
                if peek && app.store().snapshot().shown_peek(window.as_str()).is_none() {
                    app.dispatch_quietly(Action::OpenPeek {
                        window: window.clone(),
                        url: "https://peek.example/".into(),
                        source: Some(start.clone()),
                    });
                }
                app.dispatch_quietly(Action::FocusWindow {
                    window: front.clone(),
                });
                app.bridge.lock().leave_states.clear();
                if let Some(leave) = leave {
                    app.bridge.lock().leave_states.insert(page, leave);
                }
                app.take_effects();
                let before = app.store().snapshot();
                let case = format!("{bits:06b} {reason} {leave:?}");
                assert_eq!(
                    &before.active_tab(window.as_str()).unwrap().id,
                    start,
                    "{case}"
                );
                assert_eq!(before.focus_order.first(), Some(front), "{case}");
                assert_eq!(before.shown_peek(window.as_str()).is_some(), peek, "{case}");
                assert_eq!(before.split_of(tab.as_str()).is_some(), split, "{case}");
                app.on_activation_requested(page, reason);
                let after = app.store().snapshot();
                let dialog = matches!(leave, Some(LeaveState::Asking | LeaveState::Prompting));
                let blocked =
                    owned && !shown && !dialog && matches!(reason, "page" | "window" | "focus");
                let focus = !blocked && reason != EXTENSION_ACTIVATION;
                assert_eq!(
                    &after.active_tab(window.as_str()).unwrap().id,
                    if blocked { start } else { tab },
                    "{case}"
                );
                assert_eq!(
                    after.focus_order.first(),
                    Some(if focus { &window } else { front }),
                    "{case}"
                );
                assert_eq!(
                    app.take_effects()
                        .iter()
                        .any(|e| matches!(e, ShellEffect::FocusWindow { .. })),
                    focus,
                    "{case}"
                );
                if blocked {
                    assert_eq!(
                        before.shown_peek(window.as_str()),
                        after.shown_peek(window.as_str()),
                        "{case}"
                    );
                }
            }
        }
    }
}

#[test]
fn background_cli_activation_cannot_follow_the_strip_or_count_a_switch() {
    let _started = crate::telemetry::test_client::start_isolated(true);
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = World::new(1);
    let app = &world.app;
    let window = app.focused_window().unwrap();
    let native = app.engine_window(&window).unwrap();
    let page = world.engine_tab(&world.hidden[0]);
    let later = app.clock_now() + crate::strip_follow::ECHO_WINDOW * 2;
    app.set_clock(move || later);
    world.engine.set_service_handler("ac_cli_owns_tab", |_, _| {
        Ok(json!({"owned":true, "shown":false}))
    });
    let period = crate::counted::current_period();
    telemetry::counts::take(period.as_ref());
    for _ in 0..2 {
        world.engine.activate_tab(native, page).unwrap();
        world.engine.emit(EngineEvent::ActivationRequested {
            tab: page,
            reason: "page".into(),
            from_other_app: false,
        });
        world.pump();
        assert_eq!(app.active_tab().as_ref(), Some(&world.front));
        assert_eq!(
            world.engine.active_tab(native),
            Some(world.engine_tab(&world.front))
        );
    }
    let counts = telemetry::counts::take(period.as_ref());
    assert_eq!(
        counts.get("engine_background_cli_activations_suppressed"),
        Some(&json!(2))
    );
    assert!(!counts.contains_key("engine_page_activations"));
    app.dispatch_action(Action::ActivateTab {
        tab: world.hidden[0].clone(),
    })
    .unwrap();
    world.pump();
    assert_eq!(world.engine.active_tab(native), Some(page));
}

#[test]
fn background_cli_activation_from_a_press_leaves_split_and_overlays_alone() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = World::new(1);
    let app = &world.app;
    let window = app.focused_window().unwrap();
    let tab = &world.hidden[0];
    let page = world.engine_tab(tab);
    app.dispatch_action(Action::SplitTabs {
        tabs: vec![world.front.clone(), tab.clone()],
        orientation: state::model::Orientation::Horizontal,
    })
    .unwrap();
    app.dispatch_action(Action::ActivateTab {
        tab: world.front.clone(),
    })
    .unwrap();
    world.pump();
    let press = json!({"tab":page.get(), "data":{}});
    for shown in [false, true] {
        world
            .engine
            .set_service_handler("ac_cli_owns_tab", move |_, _| {
                Ok(json!({"owned":true, "shown":shown}))
            });
        app.note_page_press(&press);
        assert_eq!(
            app.active_tab().as_ref(),
            Some(if shown { tab } else { &world.front })
        );
        assert_eq!(app.bridge.lock().page_presses.contains(&window), shown);
    }
}
