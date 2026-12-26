use ardia_state::boosts::{Boost, encode_boost};
use ardia_state::{Action, ProfileId, TabId};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

use crate::UiHost;
use crate::mock::HostCall;
use crate::msg::Msg;
use crate::site::model::ZapPick;
use crate::tests::settings_profiles::settings;
use crate::tests::support::Browser;

fn leaked(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

fn page(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://news.example/story");
    (browser, tab)
}

fn profile(browser: &Browser) -> ProfileId {
    browser
        .state()
        .active_tab(browser.window.as_str())
        .map(|tab| tab.profile_id.clone())
        .expect("an active tab")
}

fn boosts(browser: &Browser) -> Vec<Boost> {
    browser.state().boosts_of(&profile(browser)).to_vec()
}

fn open_panel(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::command("boostThisSite"), window, cx)
        })
        .expect("open");
    cx.run_until_parked();
    assert!(browser.bounds(cx, "site-boosts").is_some());
}

fn add(browser: &Browser, cx: &mut TestAppContext, boost: Boost) {
    browser.act(
        cx,
        Action::AddBoost {
            profile: profile(browser),
            boost: Box::new(boost),
        },
    );
}

fn new_boost_in_editor(browser: &Browser, cx: &mut TestAppContext) -> Boost {
    open_panel(browser, cx);
    browser.click(cx, "boost-new");
    assert!(browser.bounds(cx, "boost-editor").is_some());
    boosts(browser).pop().expect("the new boost")
}

fn stored(browser: &Browser, id: &str) -> Boost {
    boosts(browser)
        .into_iter()
        .find(|boost| boost.id == id)
        .expect("the boost is stored")
}

#[gpui::test]
fn new_boost_in_the_popover_is_for_this_site_and_opens_the_editor(cx: &mut TestAppContext) {
    let (browser, _tab) = page(cx);
    open_panel(&browser, cx);
    assert!(boosts(&browser).is_empty());
    browser.click(cx, "boost-new");
    let made = boosts(&browser);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].domain, "news.example");
    assert!(browser.bounds(cx, "boost-editor").is_some());
}

#[gpui::test]
fn the_popover_lists_this_sites_boosts_including_off_ones_and_toggles_them(
    cx: &mut TestAppContext,
) {
    let (browser, _tab) = page(cx);
    let on = Boost::create("news.example", 0.0);
    let off = Boost {
        enabled: false,
        ..Boost::create("news.example", 0.0)
    };
    let elsewhere = Boost::create("elsewhere.example", 0.0);
    for boost in [&on, &off, &elsewhere] {
        add(&browser, cx, boost.clone());
    }
    open_panel(&browser, cx);
    assert!(
        browser
            .bounds(cx, leaked(format!("boost-row:{}", on.id)))
            .is_some()
    );
    assert!(
        browser
            .bounds(cx, leaked(format!("boost-row:{}", off.id)))
            .is_some()
    );
    assert!(
        browser
            .bounds(cx, leaked(format!("boost-row:{}", elsewhere.id)))
            .is_none()
    );
    browser.click(cx, leaked(format!("boost-toggle:{}", on.id)));
    browser.click(cx, leaked(format!("boost-toggle:{}", off.id)));
    assert!(!stored(&browser, &on.id).enabled);
    assert!(stored(&browser, &off.id).enabled);
}

#[gpui::test]
fn dragging_the_colour_wheel_previews_then_saves_and_clears_the_preview(cx: &mut TestAppContext) {
    let (browser, tab) = page(cx);
    let made = new_boost_in_editor(&browser, cx);
    let wheel = browser.bounds(cx, "boost-wheel").expect("the wheel");
    let start = wheel.center() + point(px(40.), px(0.));
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    let previews = browser
        .host
        .calls()
        .into_iter()
        .filter(|call| matches!(call, HostCall::PreviewBoost(id, _) if *id == tab))
        .count();
    assert!(previews > 0);
    assert!(stored(&browser, &made.id).colors.is_none());
    visual.simulate_mouse_up(start, gpui::MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert!(
        browser
            .host
            .calls()
            .contains(&HostCall::ClearBoostPreview(tab))
    );
    assert!(stored(&browser, &made.id).colors.is_some());
}

#[gpui::test]
fn a_zap_pick_lands_in_the_boosts_zaps(cx: &mut TestAppContext) {
    let (browser, tab) = page(cx);
    let made = new_boost_in_editor(&browser, cx);
    browser.click(cx, "boost-zap");
    assert!(
        browser
            .host
            .calls()
            .contains(&HostCall::BoostZapStart(tab.clone()))
    );
    browser.host.set_zap_pick(
        tab,
        ZapPick {
            selector: ".ad".into(),
            matches: 3,
            levels: vec![".ad".into(), ".ads".into()],
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "boost-zap-pick").is_some());
    browser.click(cx, "boost-zap-confirm");
    assert_eq!(stored(&browser, &made.id).zaps, vec![".ad".to_owned()]);
}

fn click_in_settings(
    handle: gpui::WindowHandle<crate::settings::SettingsWindowView>,
    cx: &mut TestAppContext,
    selector: &'static str,
    from_right: Option<f32>,
) {
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    let bounds = visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"));
    let at = match from_right {
        Some(inset) => point(bounds.right() - px(inset), bounds.center().y),
        None => bounds.center(),
    };
    visual.simulate_click(at, Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn importing_a_code_in_settings_previews_then_adds_the_boost(cx: &mut TestAppContext) {
    let (host, handle, _visual) = settings(cx, |_| {});
    let shared = Boost {
        name: "Calm".into(),
        css: "body { color: red }".into(),
        ..Boost::create("example.com", 0.0)
    };
    let code = encode_boost(&shared).expect("a shareable boost");
    click_in_settings(handle, cx, "setting:profiles.importBoost", Some(70.0));
    cx.simulate_input(handle.into(), &code);
    cx.run_until_parked();
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    assert!(visual.debug_bounds("boost-import-preview").is_some());
    click_in_settings(handle, cx, "boost-import-add", None);
    let state = host.store().snapshot();
    let imported = state.boosts_of(&ProfileId::default_profile());
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0].name, "Calm");
    assert_eq!(imported[0].domain, "example.com");
}

#[gpui::test]
fn deleting_in_settings_asks_first(cx: &mut TestAppContext) {
    let boost = Boost::create("example.com", 0.0);
    let id = boost.id.clone();
    let (host, handle, _visual) = settings(cx, |host| {
        host.dispatch(Action::AddBoost {
            profile: ProfileId::default_profile(),
            boost: Box::new(boost),
        })
    });
    let count = || {
        host.store()
            .snapshot()
            .boosts_of(&ProfileId::default_profile())
            .len()
    };
    host.set_confirm_answer(false);
    click_in_settings(handle, cx, leaked(format!("boost-delete:{id}")), None);
    assert_eq!(count(), 1);
    host.set_confirm_answer(true);
    click_in_settings(handle, cx, leaked(format!("boost-delete:{id}")), None);
    assert_eq!(count(), 0);
}
