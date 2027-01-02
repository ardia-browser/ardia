use std::sync::Arc;

use app::{AppCoordinator, CoordinatorConfig};
use engine::{BrowserEngine, MockBrowserEngine};
use state::actions::{Action, NewTab};
use state::ids::IdGen;
use state::persistence::session::{LoadOptions, SessionData};
use state::windows::WindowKind;
use state::{BrowserState, BrowserStore, TabId, WindowId};
use ui::UiHost;
use ui::host::ExtensionCommand;

fn coordinator(engine: &Arc<MockBrowserEngine>) -> Arc<AppCoordinator> {
    let store = Arc::new(BrowserStore::in_memory(
        BrowserState::from_session(
            SessionData::fresh(LoadOptions::default()),
            1_795_000_000_000,
        ),
        IdGen::with_launch("side-panel-close"),
    ));
    let shared: Arc<dyn BrowserEngine> = engine.clone();
    let app = AppCoordinator::new(store, shared, CoordinatorConfig::default());
    app.set_waker(|| {});
    app.start();
    pump(&app);
    app
}

fn pump(app: &AppCoordinator) {
    for _ in 0..12 {
        if app.pump().rounds == 0 {
            break;
        }
    }
}

fn main_window(app: &AppCoordinator) -> WindowId {
    let existing = app
        .store()
        .snapshot()
        .windows
        .values()
        .find(|w| w.kind == WindowKind::Main)
        .map(|w| w.id.clone());
    existing.unwrap_or_else(|| {
        app.dispatch_action(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        })
        .expect("a window opens")
        .window
        .expect("a window")
    })
}

fn open_tab(app: &AppCoordinator, window: &WindowId, url: &str) -> TabId {
    app.dispatch_action(Action::NewTab {
        window: window.clone(),
        tab: NewTab {
            url: Some(url.into()),
            ..NewTab::default()
        },
    })
    .expect("a tab opens");
    pump(app);
    show(app, window);
    app.store()
        .snapshot()
        .tabs
        .values()
        .find(|tab| tab.window_id == *window && tab.url == url)
        .map(|tab| tab.id.clone())
        .expect("the tab is open")
}

fn show(app: &AppCoordinator, window: &WindowId) {
    pump(app);
    let _ = app.side_panel(window);
    pump(app);
}

fn switch_to(app: &AppCoordinator, window: &WindowId, tab: &TabId) {
    app.dispatch(Action::ActivateTab { tab: tab.clone() });
    show(app, window);
}

fn showing(app: &AppCoordinator, window: &WindowId) -> bool {
    app.side_panel(window).is_some()
}

fn own_panel_page(engine: &MockBrowserEngine, app: &AppCoordinator, tab: &TabId, path: &str) {
    let engine_tab = app.engine_tab(tab).expect("a live page");
    engine.set_tab_side_panel(engine_tab, "a", path);
}

#[derive(Clone, Copy)]
enum Close {
    Button,
    Toolbar,
}

fn close(app: &AppCoordinator, window: &WindowId, by: Close) {
    match by {
        Close::Button => app.extension_command(ExtensionCommand::CloseSidePanel(window.clone())),
        Close::Toolbar => app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        }),
    }
    show(app, window);
}

#[test]
fn closing_a_panel_that_shows_the_same_page_on_every_tab_closes_it_in_the_window() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        assert!(showing(&app, &window), "the side panel opens");
        switch_to(&app, &window, &two);
        assert!(showing(&app, &window), "it stays open on the next tab");

        close(&app, &window, by);
        assert!(!showing(&app, &window));
        switch_to(&app, &window, &one);
        assert!(
            !showing(&app, &window),
            "the tab it was opened on doesn't bring it back"
        );
        open_tab(&app, &window, "https://three.example/");
        assert!(!showing(&app, &window), "nor does a new tab");
        app.begin_shutdown();
    }
}

#[test]
fn a_tab_with_its_own_panel_page_keeps_it_when_another_tab_closes_its_panel() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        own_panel_page(&engine, &app, &two, "panel.html?tab=2");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        switch_to(&app, &window, &two);
        assert!(showing(&app, &window));

        close(&app, &window, by);
        assert!(!showing(&app, &window));
        switch_to(&app, &window, &one);
        assert!(
            showing(&app, &window),
            "the first tab's own panel page is still open"
        );
        switch_to(&app, &window, &two);
        assert!(
            !showing(&app, &window),
            "the tab it was closed on stays closed"
        );
        app.begin_shutdown();
    }
}

#[test]
fn closing_the_default_page_keeps_it_closed_while_a_tab_keeps_its_own_page() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        switch_to(&app, &window, &two);
        assert!(
            showing(&app, &window),
            "the default page shows on the next tab"
        );

        close(&app, &window, by);
        assert!(!showing(&app, &window));
        switch_to(&app, &window, &three);
        assert!(
            !showing(&app, &window),
            "a tab that hasn't shown it yet doesn't bring the default page back"
        );
        open_tab(&app, &window, "https://four.example/");
        assert!(!showing(&app, &window), "nor does a new tab");
        switch_to(&app, &window, &one);
        assert!(
            showing(&app, &window),
            "the first tab's own page is still open"
        );

        switch_to(&app, &window, &three);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        assert!(showing(&app, &window), "the toolbar button opens it again");
        app.begin_shutdown();
    }
}

#[test]
fn a_panel_turned_on_for_some_tabs_closes_only_on_the_tab_it_is_closed_on() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        engine.set_side_panel_off_by_default("a");
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        open_tab(&app, &window, "https://elsewhere.example/");
        own_panel_page(&engine, &app, &one, "panel.html");
        own_panel_page(&engine, &app, &two, "panel.html");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        switch_to(&app, &window, &two);
        assert!(
            showing(&app, &window),
            "the same page shows on the second tab"
        );

        close(&app, &window, by);
        assert!(!showing(&app, &window));
        switch_to(&app, &window, &one);
        assert!(showing(&app, &window), "the first tab keeps its panel");
        switch_to(&app, &window, &two);
        assert!(
            !showing(&app, &window),
            "the tab it was closed on stays closed"
        );
        app.begin_shutdown();
    }
}

#[test]
fn opening_the_panel_again_brings_the_default_page_back_on_the_tab_it_was_closed_on() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        switch_to(&app, &window, &two);
        switch_to(&app, &window, &three);
        assert!(showing(&app, &window));

        close(&app, &window, by);
        switch_to(&app, &window, &two);
        assert!(!showing(&app, &window));
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        assert!(showing(&app, &window), "the toolbar button opens it again");
        switch_to(&app, &window, &three);
        assert!(
            showing(&app, &window),
            "the default page is open again on the tab it was closed on"
        );
        app.begin_shutdown();
    }
}

#[test]
fn closing_the_panel_right_after_a_tab_switch_closes_the_page_it_shows() {
    let engine = Arc::new(MockBrowserEngine::started());
    let app = coordinator(&engine);
    let window = main_window(&app);
    let one = open_tab(&app, &window, "https://one.example/");
    let two = open_tab(&app, &window, "https://two.example/");
    switch_to(&app, &window, &one);
    app.extension_command(ExtensionCommand::ToggleSidePanel {
        window: window.clone(),
        extension_id: "a".into(),
    });
    show(&app, &window);
    assert!(showing(&app, &window));

    app.dispatch(Action::ActivateTab { tab: two });
    app.extension_command(ExtensionCommand::CloseSidePanel(window.clone()));
    show(&app, &window);
    assert!(!showing(&app, &window));
    switch_to(&app, &window, &one);
    assert!(
        !showing(&app, &window),
        "the page it showed stays closed on the tab it was opened on"
    );
    app.begin_shutdown();
}

#[test]
fn reopening_one_tabs_panel_leaves_another_tabs_closed_panel_closed() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        own_panel_page(&engine, &app, &two, "panel.html?tab=2");
        own_panel_page(&engine, &app, &three, "panel.html?tab=3");
        switch_to(&app, &window, &one);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        for tab in [&one, &two, &three] {
            switch_to(&app, &window, tab);
            assert!(showing(&app, &window), "each tab shows its own panel page");
        }

        for tab in [&one, &two] {
            switch_to(&app, &window, tab);
            close(&app, &window, by);
            assert!(!showing(&app, &window));
        }
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        assert!(showing(&app, &window), "the second tab's panel opens again");

        switch_to(&app, &window, &one);
        assert!(
            !showing(&app, &window),
            "the first tab's panel stays closed"
        );
        switch_to(&app, &window, &two);
        assert!(showing(&app, &window), "the second tab's panel stays open");
        switch_to(&app, &window, &three);
        assert!(showing(&app, &window), "the third tab's panel never closed");
        app.begin_shutdown();
    }
}

#[test]
fn opening_a_closed_panel_again_on_another_tab_loads_a_new_page() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        switch_to(&app, &window, &one);
        let toggle = || {
            app.extension_command(ExtensionCommand::ToggleSidePanel {
                window: window.clone(),
                extension_id: "a".into(),
            });
            show(&app, &window);
        };
        toggle();
        let before = engine.live_tabs();
        switch_to(&app, &window, &two);
        let shared = engine
            .live_tabs()
            .into_iter()
            .find(|tab| !before.contains(tab))
            .expect("the default page opens on the next tab");

        close(&app, &window, by);
        switch_to(&app, &window, &three);
        toggle();
        assert!(showing(&app, &window), "the toolbar button opens it again");
        assert!(
            !engine.live_tabs().contains(&shared),
            "with a new page, not the closed one"
        );
        switch_to(&app, &window, &two);
        assert!(
            showing(&app, &window),
            "the tab it was closed on shows the new page"
        );
        app.begin_shutdown();
    }
}

#[test]
fn closing_the_last_open_page_keeps_another_tabs_closed_panel_closed() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        switch_to(&app, &window, &one);
        let toggle = || {
            app.extension_command(ExtensionCommand::ToggleSidePanel {
                window: window.clone(),
                extension_id: "a".into(),
            });
            show(&app, &window);
        };
        toggle();
        for tab in [&three, &two, &one] {
            switch_to(&app, &window, tab);
            assert!(showing(&app, &window), "the panel is open on every tab");
        }

        close(&app, &window, by);
        switch_to(&app, &window, &two);
        assert!(showing(&app, &window), "the default page is still open");
        close(&app, &window, by);
        for tab in [&one, &three, &two] {
            switch_to(&app, &window, tab);
            assert!(!showing(&app, &window), "the panel is closed on every tab");
        }
        let four = open_tab(&app, &window, "https://four.example/");
        own_panel_page(&engine, &app, &four, "panel.html?tab=4");
        switch_to(&app, &window, &two);
        switch_to(&app, &window, &four);
        assert!(
            !showing(&app, &window),
            "nothing opens by itself once the last page is closed"
        );

        switch_to(&app, &window, &two);
        toggle();
        assert!(showing(&app, &window), "the default page opens again");
        switch_to(&app, &window, &three);
        assert!(showing(&app, &window), "on the other tab that shows it too");
        switch_to(&app, &window, &one);
        assert!(
            !showing(&app, &window),
            "the first tab's own page stays closed"
        );
        toggle();
        assert!(
            showing(&app, &window),
            "until it is opened there, which takes one click"
        );
        app.begin_shutdown();
    }
}

#[test]
fn opening_a_page_a_tab_used_to_show_leaves_that_tabs_closed_panel_closed() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        let off = open_tab(&app, &window, "https://off.example/");
        own_panel_page(&engine, &app, &one, "panel.html?tab=1");
        switch_to(&app, &window, &one);
        let toggle = || {
            app.extension_command(ExtensionCommand::ToggleSidePanel {
                window: window.clone(),
                extension_id: "a".into(),
            });
            show(&app, &window);
        };
        toggle();
        switch_to(&app, &window, &two);
        assert!(showing(&app, &window));
        close(&app, &window, by);

        own_panel_page(&engine, &app, &two, "panel.html?tab=2");
        toggle();
        assert!(showing(&app, &window), "the second tab opens its own page");
        let off = app.engine_tab(&off).expect("a live page");
        engine.set_tab_has_side_panels(off, false);
        close(&app, &window, by);
        assert!(!showing(&app, &window));

        switch_to(&app, &window, &three);
        toggle();
        assert!(showing(&app, &window), "the default page opens again");
        switch_to(&app, &window, &two);
        assert!(
            !showing(&app, &window),
            "the second tab's own page stays closed"
        );
        app.begin_shutdown();
    }
}

#[test]
fn closing_a_shared_page_and_then_the_last_open_one_shuts_the_panel() {
    for by in [Close::Button, Close::Toolbar] {
        let engine = Arc::new(MockBrowserEngine::started());
        let app = coordinator(&engine);
        let window = main_window(&app);
        let one = open_tab(&app, &window, "https://one.example/");
        let two = open_tab(&app, &window, "https://two.example/");
        let three = open_tab(&app, &window, "https://three.example/");
        let four = open_tab(&app, &window, "https://four.example/");
        own_panel_page(&engine, &app, &two, "panel.html?tab=2");
        own_panel_page(&engine, &app, &four, "panel.html?tab=4");
        switch_to(&app, &window, &three);
        app.extension_command(ExtensionCommand::ToggleSidePanel {
            window: window.clone(),
            extension_id: "a".into(),
        });
        show(&app, &window);
        for tab in [&two, &one] {
            switch_to(&app, &window, tab);
            assert!(showing(&app, &window));
        }

        close(&app, &window, by);
        switch_to(&app, &window, &two);
        assert!(
            showing(&app, &window),
            "the second tab's own page is still open"
        );
        close(&app, &window, by);
        switch_to(&app, &window, &four);
        assert!(
            !showing(&app, &window),
            "no page is open any more, so a tab with its own page opens none"
        );
        app.begin_shutdown();
    }
}
