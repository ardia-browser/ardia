use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use app::{AppCoordinator, CoordinatorConfig};
use engine::mock::MockCall;
use engine::mock_gate::HeldKind;
use engine::{EngineBackend, EngineEvent, MockBrowserEngine, NativeWindowHandle, Rect};
use parking_lot::Mutex;
use state::actions::Action;
use state::{TabId, WindowId};
use ui::window::switch_hold::SWITCH_HOLD_TIMEOUT;

use crate::common::{Harness, fresh_store};

struct MacLinkTab {
    h: Harness,
    opener: TabId,
    tab: TabId,
    now: Arc<Mutex<Instant>>,
}

fn mac_link_tab() -> MacLinkTab {
    mac_link_tab_after("https://linked.test/", |_, _| {})
}

fn mac_link_tab_after(url: &str, before_the_link: impl FnOnce(&Harness, &WindowId)) -> MacLinkTab {
    let now = Arc::new(Mutex::new(Instant::now()));
    let reading = now.clone();
    let h = Harness::prepared(
        fresh_store("link-tab-first-paint"),
        MockBrowserEngine::started().reporting(EngineBackend::Mac),
        CoordinatorConfig {
            scratch: true,
            ..CoordinatorConfig::default()
        },
        |h| h.app.set_clock(move || *reading.lock()),
    );
    let window = h.window();
    h.app.attach_app_window(
        &window,
        NativeWindowHandle(std::ptr::dangling_mut::<std::ffi::c_void>()),
        Rect::new(240.0, 45.0, 700.0, 560.0),
    );
    let opener = h.open_active("https://opener.test/");
    let engine_window = h
        .app
        .engine_window(&window)
        .expect("the window has a Browser");
    let opener_page = h.live(&opener);
    before_the_link(&h, &window);
    h.pump();
    let link = h
        .engine
        .simulate_link_tab(engine_window, opener_page, "foreground_tab")
        .expect("Chromium inserts the link's tab");
    h.engine.set_page(link, url, false).expect("page");
    h.engine.emit(EngineEvent::UrlChanged {
        tab: link,
        url: url.into(),
    });
    h.engine.emit(EngineEvent::TabActivated {
        window: engine_window,
        tab: link,
    });
    h.pump();
    let tab = h
        .state()
        .tabs
        .keys()
        .find(|tab| h.app.engine_tab(tab) == Some(link))
        .cloned()
        .expect("the link's tab is listed");
    MacLinkTab {
        h,
        opener,
        tab,
        now,
    }
}

fn reads_undrawn(app: &AppCoordinator, tab: &TabId) -> Option<bool> {
    ui::UiHost::page_frame(app, tab).map(|frame| frame.widget_hidden)
}

#[test]
fn a_links_tab_listed_behind_another_profile_is_not_held_for_its_paint() {
    let MacLinkTab { h, tab, .. } =
        mac_link_tab_after("chrome-extension://abc/page.html", |h, window| {
            let work = h
                .act(Action::CreateProfile {
                    name: "Work".into(),
                    color: None,
                    icon: None,
                })
                .profile
                .expect("a profile");
            h.act(Action::SwitchProfile {
                window: window.clone(),
                profile: work,
            });
        });
    assert_ne!(h.active(&h.window()), tab, "the link's tab stays behind");
    assert_eq!(
        reads_undrawn(&h.app, &tab),
        None,
        "a tab that didn't open in front gets no first paint wait, so showing it later never keeps another profile's page up"
    );
}

#[test]
fn a_links_new_tab_on_the_mac_reads_as_undrawn_until_its_page_paints() {
    let MacLinkTab { h, opener, tab, .. } = mac_link_tab();
    let painted = Arc::new(AtomicBool::new(false));
    let answers = painted.clone();
    h.engine.set_evaluator(move |_, _| {
        let painted = answers.load(Ordering::SeqCst);
        Ok(Some(serde_json::Value::Bool(painted)))
    });
    for _ in 0..3 {
        assert_eq!(
            reads_undrawn(&h.app, &tab),
            Some(true),
            "the window takes the link's new tab for drawn before its page painted"
        );
        h.pump();
    }
    assert_ne!(reads_undrawn(&h.app, &opener), Some(true));
    painted.store(true, Ordering::SeqCst);
    assert_eq!(reads_undrawn(&h.app, &tab), Some(true));
    h.pump();
    assert_eq!(reads_undrawn(&h.app, &tab), Some(false));
}

#[test]
fn a_links_new_tab_that_never_paints_is_asked_once_at_a_time_and_only_for_the_hold() {
    let MacLinkTab {
        h,
        opener,
        tab,
        now,
    } = mac_link_tab();
    h.engine
        .gate()
        .hold(|kind| matches!(kind, HeldKind::Evaluate { .. }));
    let asked = || {
        h.engine
            .calls()
            .iter()
            .filter(|call| {
                matches!(call, MockCall::Evaluate(_, code) if code.contains("first-contentful-paint"))
            })
            .count()
    };
    let before = asked();
    for _ in 0..3 {
        assert_eq!(
            reads_undrawn(&h.app, &tab),
            Some(true),
            "the window takes the link's new tab for drawn before its page painted"
        );
        h.app.poll_parked();
    }
    assert_eq!(asked(), before + 1);
    *now.lock() += SWITCH_HOLD_TIMEOUT;
    assert_eq!(
        reads_undrawn(&h.app, &tab),
        Some(true),
        "the hold ends at its own limit, so a page that never paints counts as timed out"
    );
    for next in [&opener, &tab] {
        h.act(Action::ActivateTab { tab: next.clone() });
    }
    assert_eq!(
        reads_undrawn(&h.app, &tab),
        Some(false),
        "coming back to a tab that was left unpainted doesn't hold the switch again"
    );
    assert_eq!(asked(), before + 1);
}
