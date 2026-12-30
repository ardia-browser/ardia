use ::platform::{LogicalRect, WindowStateFlag};
use engine::EngineEvent;
use state::Action;
use state::windows::WindowKind;

use crate::coordinator::ShellEffect;
use crate::coordinator::tests::plain_app;
use crate::host_window::fake::{DesktopProfile, FakeHostWindowBridge, FakeWindowEntry};

#[test]
fn menu_keys_for_a_minimized_window_show_it_before_they_act() {
    let (app, mock) = plain_app();
    let window = app
        .dispatch_action(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some("https://one.example/".into()),
            frame: None,
        })
        .expect("window")
        .window
        .expect("window id");
    app.dispatch_action(Action::NewTab {
        window: window.clone(),
        tab: Default::default(),
    })
    .unwrap();
    app.pump();
    app.take_effects();

    let bridge = FakeHostWindowBridge::for_profile(DesktopProfile::MacOs);
    let _guard = crate::host_window::install_test_bridge(bridge.clone());
    let mut minimized = FakeWindowEntry::visible(1, LogicalRect::new(0.0, 0.0, 800.0, 600.0));
    minimized.geometry.flags = minimized
        .geometry
        .flags
        .with(WindowStateFlag::Miniaturized, true);
    bridge.set_window(window.clone(), minimized);

    let tabs = || {
        app.store()
            .snapshot()
            .window(window.as_str())
            .map_or(0, |w| w.tab_ids.len())
    };
    let brought_back = |command: &str| {
        mock.emit(EngineEvent::MenuCommand {
            command: command.into(),
            arg: None,
        });
        app.pump();
        app.take_effects().contains(&ShellEffect::FocusWindow {
            window: window.clone(),
        })
    };

    let open = tabs();
    let shown_for_close = brought_back("closeTab");
    assert_eq!(tabs(), open, "closeTab closed a tab nobody could see");
    assert!(shown_for_close, "closeTab left the window minimized");
    assert!(brought_back("newTab"), "newTab left the window minimized");
    assert_eq!(
        tabs(),
        open + 1,
        "newTab didn't run in the window it showed"
    );
}
