use app::coordinator::{CoordinatorConfig, ShellEffect};
use engine::{BrowserEngine, EngineBackend, MockBrowserEngine, TabOffer};
use state::actions::{Action, NewTab};
use state::windows::WindowKind;
use state::{ProfileId, WindowId};

use crate::common::{Harness, fresh_store};

const PAGES: [&str; 7] = [
    "chrome://settings/",
    "chrome://help/",
    "chrome://extensions/shortcuts",
    "chrome://password-manager/passwords",
    "ardia://settings/cookies",
    "about:settings",
    "view-source:chrome://settings/",
];

fn incognito(h: &Harness) -> WindowId {
    h.act(Action::OpenWindow {
        kind: WindowKind::Incognito,
        profile: Some(ProfileId::default_profile()),
        url: None,
        frame: None,
    })
    .window
    .expect("an Incognito window")
}

fn private_loads_of_regular_only_pages(h: &Harness) -> usize {
    h.state()
        .tabs
        .values()
        .filter(|t| t.is_incognito())
        .filter(|t| {
            let url = t.live.navigation.as_deref().unwrap_or(&t.url);
            ["settings", "help", "extensions", "password-manager"]
                .iter()
                .any(|page| url.contains(&format!("://{page}")))
        })
        .count()
}

fn shows_in_front(h: &Harness, window: &WindowId, page: &str) {
    let tab = h.active(window);
    assert_eq!(h.tab_profile(&tab), ProfileId::default_profile(), "{page}");
    let engine_tab = h.live(&tab);
    let profile = h.engine.tab_info(engine_tab).unwrap().profile.unwrap();
    assert!(!h.engine.profile_info(profile).unwrap().off_the_record);
    assert_eq!(h.state().focus_order.first(), Some(window), "{page}");
    assert_eq!(private_loads_of_regular_only_pages(h), 0, "{page}");
}

#[test]
fn settings_pages_typed_in_incognito_open_in_the_regular_window() {
    for page in PAGES {
        let h = Harness::new("regular-only-typed");
        let regular = h.window();
        let private = incognito(&h);
        let typed_in = h.active(&private);
        let before = h.url(&typed_in);
        h.act(Action::Navigate {
            tab: typed_in.clone(),
            input: page.into(),
        });
        shows_in_front(&h, &regular, page);
        assert_eq!(h.url(&typed_in), before, "the Incognito tab stays put");
        assert_eq!(h.active(&private), typed_in);
    }
}

#[test]
fn settings_pages_opened_as_new_incognito_tabs_or_windows_open_in_a_regular_window() {
    for page in PAGES {
        let h = Harness::new("regular-only-new");
        let regular = h.window();
        let private = incognito(&h);
        let tabs = h.state().window(private.as_str()).unwrap().tab_ids.len();
        h.act(Action::NewTab {
            window: private.clone(),
            tab: NewTab {
                url: Some(page.into()),
                ..NewTab::default()
            },
        });
        shows_in_front(&h, &regular, page);
        let state = h.state();
        assert_eq!(state.window(private.as_str()).unwrap().tab_ids.len(), tabs);

        h.act(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: Some(ProfileId::default_profile()),
            url: Some(page.into()),
            frame: None,
        });
        assert_eq!(h.windows(WindowKind::Incognito).len(), 1, "{page}");
        shows_in_front(&h, &regular, page);
    }
}

#[test]
fn with_only_incognito_open_a_settings_page_gets_a_new_regular_window() {
    let h = Harness::new("regular-only-alone");
    let private = incognito(&h);
    h.act(Action::CloseWindow { window: h.window() });
    assert!(h.windows(WindowKind::Main).is_empty());
    h.act(Action::Navigate {
        tab: h.active(&private),
        input: "chrome://settings/".into(),
    });
    shows_in_front(&h, &h.window(), "chrome://settings/");
    assert_eq!(h.windows(WindowKind::Incognito), [private]);
}

#[test]
fn other_pages_still_open_in_incognito() {
    for page in [
        "chrome://version/",
        "chrome://history/",
        "https://settings.example/",
        "https://example.com/?u=chrome://settings/",
    ] {
        let h = Harness::new("regular-only-others");
        let regular = h.window();
        let tabs = h.state().window(regular.as_str()).unwrap().tab_ids.len();
        let private = incognito(&h);
        let tab = h.active(&private);
        h.act(Action::Navigate {
            tab: tab.clone(),
            input: page.into(),
        });
        let state = h.state();
        assert_eq!(state.window(regular.as_str()).unwrap().tab_ids.len(), tabs);
        assert_eq!(state.focus_order.first(), Some(&private), "{page}");
        assert!(h.tab_profile(&tab).is_incognito(), "{page}");
    }
}

#[test]
fn a_settings_tab_the_engine_opens_from_incognito_brings_its_window_forward() {
    for (url, user_gesture, in_incognito, comes_forward) in [
        ("chrome://settings/addresses", true, true, true),
        ("chrome://password-manager/passwords", true, true, true),
        ("chrome://settings/addresses", false, true, false),
        ("chrome://settings/addresses", true, false, false),
        ("https://linked.example/", true, true, false),
    ] {
        for backend in [EngineBackend::Linux, EngineBackend::Windows] {
            let name = format!("{backend:?} {url} {user_gesture} {in_incognito}");
            let h = Harness::started(
                fresh_store("regular-only-offer"),
                MockBrowserEngine::started().reporting(backend),
                CoordinatorConfig::default(),
            );
            let regular = h.window();
            let profile = h.engine.tab_info(h.live(&h.active(&regular))).unwrap();
            let profile = profile.profile.unwrap();
            if in_incognito {
                incognito(&h);
            }
            h.app.take_effects();
            h.engine.offer_tab(
                TabOffer {
                    id: "ardiacore:90".into(),
                    url: url.into(),
                    foreground: true,
                    user_gesture,
                    profile_id: Some(profile),
                    window: h.app.engine_window(&regular),
                    ..TabOffer::default()
                },
                profile,
            );
            h.pump();
            assert_eq!(h.url(&h.active(&regular)), url, "{name}");
            let raised = h.app.take_effects().contains(&ShellEffect::FocusWindow {
                window: regular.clone(),
            });
            assert_eq!(raised, comes_forward, "{name}");
            if comes_forward {
                assert_eq!(h.state().focus_order.first(), Some(&regular), "{name}");
            }
        }
    }
}
