use super::*;
use state::tab_use::TabUse;

fn report(world: &World, tab: &TabId, main: bool, playback: &str) {
    world.engine.emit(engine::EngineEvent::PageMessage {
        tab: world.engine_tab(tab),
        message: engine::PageMessage {
            kind: "nowPlaying".into(),
            json: json!({
                "title": "Track",
                "playbackState": playback,
                "actions": ["nexttrack", "previoustrack"],
                "controllable": main,
            })
            .to_string(),
            frame_id: if main { "player" } else { "embed" }.into(),
            main_frame: main,
            origin: None,
        },
    });
    world.pump();
}

#[test]
fn a_paused_player_cannot_let_a_playing_embed_sleep() {
    let _clock = HeldClock::start();
    let world = World::without_worker(1);
    let tab = &world.hidden[0];
    report(&world, tab, true, "playing");
    report(&world, tab, true, "paused");
    report(&world, tab, false, "playing");
    let state = world.app.store().snapshot();
    let published = state.tabs[tab].live.in_use.contains(TabUse::PLAYING);
    let protected = AppCoordinator::playing_tabs(&world.app.bridge.lock(), &state).contains(tab);
    world.sleep_from_menu(&[tab]);
    assert_eq!(
        (published, protected, world.asleep(tab)),
        (true, true, false)
    );
    assert!(
        world
            .app
            .store()
            .close_unless_in_use(std::slice::from_ref(tab))
            .unwrap()
            .is_empty()
    );
    world
        .engine
        .simulate_page_message(world.engine_tab(tab), "nowPlaying", "null", "embed", false)
        .unwrap();
    world.pump();
    let state = world.app.store().snapshot();
    assert!(!state.tabs[tab].live.in_use.contains(TabUse::PLAYING));
    assert!(!AppCoordinator::playing_tabs(&world.app.bridge.lock(), &state).contains(tab));
    world.sleep_from_menu(&[tab]);
    assert!(world.asleep(tab));
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Player(bool),
    Embed(bool),
    Mute(bool),
    Switch,
    Focus,
    Sleep,
    Close,
}

fn transport(world: &World, target: &TabId) {
    use engine::TabCommand;
    use engine::mock::MockCall;
    use ui::media::session::MediaAction;

    world.engine.take_calls();
    for action in [MediaAction::Toggle, MediaAction::Ahead, MediaAction::Back] {
        world.app.run_media_action(target.clone(), action);
    }
    let mut actions = Vec::new();
    for call in world.engine.take_calls() {
        match call {
            MockCall::Tab(page, TabCommand::CallFrame { kind, frame, json }) if kind == "media" => {
                assert_eq!(page, world.engine_tab(target));
                assert_eq!(frame, "player");
                actions.push(serde_json::from_str::<Value>(&json).unwrap()["action"].clone());
            }
            MockCall::Tab(_, TabCommand::CallPage { kind, .. }) if kind == "media" => {
                panic!("a selected frame must receive its own command")
            }
            _ => {}
        }
    }
    assert_eq!(actions, [json!("toggle"), json!("next"), json!("previous")]);
}

fn exercise(mut player: bool, mut embed: bool, steps: [Step; 2]) {
    let _clock = HeldClock::start();
    let world = World::without_worker(1);
    let tab = &world.hidden[0];
    let app = &world.app;
    let other = app
        .dispatch_action(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some("https://other.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    world.pump();
    let state = app.store().snapshot();
    let here = state.tabs[tab].window_id.clone();
    let peer = state.windows[&other].active_tab().unwrap().clone();
    let profile = &state.tabs[tab].profile_id;
    let playback = |playing| if playing { "playing" } else { "paused" };
    report(&world, &peer, true, "playing");
    report(&world, tab, true, "playing");
    if !player {
        report(&world, tab, true, "paused");
    }
    report(&world, tab, false, playback(embed));
    let mut muted = false;
    let mut shown = false;
    let mut focused_here = false;
    for step in steps {
        let mut retired = false;
        match step {
            Step::Player(on) => {
                player = on;
                report(&world, tab, true, playback(on));
            }
            Step::Embed(on) => {
                embed = on;
                report(&world, tab, false, playback(on));
            }
            Step::Mute(on) => {
                muted = on;
                app.dispatch_action(Action::SetMuted {
                    tab: tab.clone(),
                    muted,
                })
                .unwrap();
            }
            Step::Switch => {
                shown = !shown;
                world.activate(if shown { tab } else { &world.front });
            }
            Step::Focus => {
                focused_here = !focused_here;
                let window = if focused_here { &here } else { &other };
                app.dispatch_action(Action::FocusWindow {
                    window: window.clone(),
                })
                .unwrap();
                assert_eq!(app.store().snapshot().focus_order.first(), Some(window));
            }
            Step::Sleep => {
                world.sleep_from_menu(&[tab]);
                retired = !shown && !player && !embed;
                assert_eq!(world.asleep(tab), retired, "{steps:?}");
            }
            Step::Close => {
                app.dispatch_action(Action::CloseTabs {
                    tabs: vec![tab.clone()],
                    last_closes_window: false,
                })
                .unwrap();
                retired = true;
            }
        }
        world.pump();
        let state = app.store().snapshot();
        let playing = !retired && (player || embed);
        let protected = AppCoordinator::playing_tabs(&app.bridge.lock(), &state);
        assert_eq!(protected.contains(tab), playing, "{steps:?}");
        assert!(protected.contains(&peer), "{steps:?}");
        assert!(
            app.sidebar_player_for(&other, profile).is_none(),
            "{steps:?}"
        );
        let local = app.sidebar_player_for(&here, profile);
        assert!(local.as_ref().is_none_or(|id| id == tab), "{steps:?}");
        if player && !shown && !retired {
            assert_eq!(local.as_ref(), Some(tab), "{steps:?}");
        }
        if retired {
            assert!(app.media_session_of(tab).is_none(), "{steps:?}");
        } else {
            assert_eq!(
                state.tabs[tab].live.in_use.contains(TabUse::PLAYING),
                playing,
                "{steps:?}"
            );
            assert_eq!(state.tabs[tab].muted, muted, "{steps:?}");
            assert_eq!(
                world.engine.tab_info(world.engine_tab(tab)).unwrap().muted,
                muted,
                "{steps:?}"
            );
            assert_eq!(
                app.media_session_of(tab).unwrap().now.is_playing(),
                player,
                "{steps:?}"
            );
        }
        let chosen = app
            .bridge
            .lock()
            .media
            .book
            .player_tab_for(&[tab.clone(), peer.clone()], None)
            .unwrap();
        assert!(
            chosen == peer || (chosen == *tab && player && !retired),
            "{steps:?}"
        );
        transport(&world, &chosen);
        if retired {
            break;
        }
    }
}

#[test]
fn frame_playback_and_transport_after_every_pair_of_events() {
    use Step::*;
    let events = [
        Player(true),
        Player(false),
        Embed(true),
        Embed(false),
        Mute(true),
        Mute(false),
        Switch,
        Focus,
        Sleep,
        Close,
    ];
    for player in [false, true] {
        for embed in [false, true] {
            for first in events {
                for second in events {
                    exercise(player, embed, [first, second]);
                }
            }
        }
    }
}
