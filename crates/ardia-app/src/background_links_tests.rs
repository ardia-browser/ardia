use std::sync::Arc;

use ardia_engine::{BrowserEngine, LinkActivation, MockBrowserEngine};
use ardia_state::actions::Action;
use ardia_state::platform::PlatformProfile;
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;

use super::{NOTICE_ID, notice_body};
use crate::CoordinatorConfig;
use crate::coordinator::{AppCoordinator, ShellEffect};
use crate::links::Batch;
use crate::notifications::NotificationResponse;
use crate::notifications::mock::MockNotifier;

const LINK: &str = "https://news.example/story?id=7";

struct Desk {
    app: Arc<AppCoordinator>,
    notifier: Arc<MockNotifier>,
    _scope: crate::control_scope::Entered,
}

impl Desk {
    fn new(patch: SettingsPatch) -> Self {
        let scope = crate::control_scope::ControlScope::isolated();
        let store = Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("background-links"),
        ));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(store, engine, CoordinatorConfig::default());
        let notifier = Arc::new(MockNotifier::default());
        assert!(app.use_notifier(notifier.clone()));
        app.start();
        let desk = Self {
            app,
            notifier,
            _scope: scope,
        };
        desk.settle();
        desk.app
            .dispatch_action(Action::UpdateSettings {
                patch,
                from_sync: false,
            })
            .unwrap();
        desk.settle();
        desk.app.take_effects();
        desk
    }

    fn settle(&self) {
        for _ in 0..12 {
            self.app.poll_parked();
            if self.app.pump().rounds == 0 && self.app.poll_parked() == 0 {
                break;
            }
        }
    }

    fn click_link_in_another_app(&self, activation: LinkActivation) {
        self.app.open_url_activated(LINK, Batch::SINGLE, activation);
        self.settle();
    }

    fn shown_url(&self) -> String {
        let state = self.app.store().snapshot();
        let window = state.focus_order.first().expect("a window");
        state
            .active_tab(window.as_str())
            .map(|tab| tab.url.clone())
            .unwrap_or_default()
    }

    fn link_tab(&self) -> Option<String> {
        let state = self.app.store().snapshot();
        state
            .tabs
            .values()
            .find(|tab| tab.url == LINK)
            .map(|tab| tab.id.to_string())
    }

    fn raised(&self) -> bool {
        self.app.take_effects().iter().any(|effect| {
            matches!(
                effect,
                ShellEffect::FocusWindow { .. }
                    | ShellEffect::FocusWindowWithToken { .. }
                    | ShellEffect::ActivateNotification { .. }
            )
        })
    }

    fn click_notice(&self, action: &str, tab: &str) {
        assert!(
            self.app
                .handle_notification_response(&NotificationResponse {
                    id: NOTICE_ID.into(),
                    action: action.into(),
                    activation_token: Some("token".into()),
                    info: vec![("tabId".into(), tab.into())],
                })
        );
    }
}

fn in_tabs(background: bool) -> SettingsPatch {
    SettingsPatch::new()
        .set("openLinksInLittleArdia", false)
        .set("openLinksInBackground", background)
}

fn offered() -> bool {
    PlatformProfile::current().capabilities.background_links()
}

#[test]
fn a_link_from_another_app_opens_behind_and_its_notice_goes_to_it() {
    let desk = Desk::new(in_tabs(true));
    desk.click_link_in_another_app(LinkActivation::Token("click".into()));
    let tab = desk.link_tab().expect("the link opens");
    if !offered() {
        assert_eq!(desk.shown_url(), LINK);
        assert!(desk.notifier.posted.lock().is_empty());
        return;
    }
    assert_ne!(desk.shown_url(), LINK);
    assert!(!desk.raised());
    let posted = desk.notifier.posted.lock().clone();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].0, NOTICE_ID);
    assert_eq!(posted[0].2, "news.example. Click to go to the tab.");

    desk.click_notice("close", &tab);
    assert_ne!(desk.shown_url(), LINK);
    assert!(!desk.raised());

    desk.click_notice("click", &tab);
    assert_eq!(desk.shown_url(), LINK);
    assert!(desk.raised());
}

#[test]
fn a_notice_for_a_closed_tab_raises_nothing() {
    let desk = Desk::new(in_tabs(true));
    desk.click_notice("click", "tab-that-closed");
    assert!(!desk.raised());
}

#[test]
fn with_the_setting_off_a_link_still_comes_to_the_front() {
    let desk = Desk::new(in_tabs(false));
    desk.click_link_in_another_app(LinkActivation::Token("click".into()));
    assert_eq!(desk.shown_url(), LINK);
    assert!(desk.raised());
    assert!(desk.notifier.posted.lock().is_empty());
}

#[test]
fn a_link_that_starts_ardia_is_shown() {
    let desk = Desk::new(in_tabs(true));
    desk.app.queue_urls([LINK.to_owned()]);
    desk.settle();
    assert_eq!(desk.shown_url(), LINK);
    assert!(desk.notifier.posted.lock().is_empty());
}

#[test]
fn a_launcher_that_already_asked_for_the_background_gets_no_notice() {
    let desk = Desk::new(in_tabs(true));
    desk.click_link_in_another_app(LinkActivation::Background);
    assert_ne!(desk.shown_url(), LINK);
    assert!(desk.notifier.posted.lock().is_empty());
}

#[test]
fn little_ardia_still_opens_in_front() {
    let desk = Desk::new(
        SettingsPatch::new()
            .set("openLinksInLittleArdia", true)
            .set("openLinksInBackground", true),
    );
    desk.click_link_in_another_app(LinkActivation::Token("click".into()));
    let little = desk
        .app
        .store()
        .snapshot()
        .windows
        .values()
        .any(|window| window.kind == WindowKind::LittleArdia);
    assert!(little);
    assert!(desk.raised());
    assert!(desk.notifier.posted.lock().is_empty());
}

#[test]
fn a_private_link_never_names_its_site() {
    let private = ardia_state::ProfileId::new("incognito:w1@default");
    assert!(private.is_incognito());
    assert_eq!(notice_body(LINK, &private), "Click to go to the tab.");
}
