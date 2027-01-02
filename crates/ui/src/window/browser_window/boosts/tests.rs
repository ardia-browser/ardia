use super::*;
use crate::tests::support::Browser;
use gpui::{Modifiers, TestAppContext};
use state::actions::PageUpdate;

fn pressed(key: &str, modifiers: Modifiers) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.into(),
        key_char: None,
        shift_consumed: false,
    }
}

#[test]
fn bare_brackets_step_the_zap_scope_and_shortcuts_with_brackets_pass_through() {
    let bare = Modifiers::none();
    assert_eq!(
        zap_key(&pressed("[", bare), true),
        Some(BoostMsg::StepZapIntensity(-1))
    );
    assert_eq!(
        zap_key(&pressed("]", bare), true),
        Some(BoostMsg::StepZapIntensity(1))
    );
    for held in [
        Modifiers::command(),
        Modifiers::control(),
        Modifiers::alt(),
        Modifiers::command_shift(),
    ] {
        assert_eq!(zap_key(&pressed("[", held), true), None);
        assert_eq!(zap_key(&pressed("]", held), true), None);
    }
}

#[test]
fn undo_is_taken_only_while_a_zap_can_be_undone() {
    let primary = keybindings::primary_modifiers();
    assert_eq!(
        zap_key(&pressed("z", primary), true),
        Some(BoostMsg::UndoZap)
    );
    assert_eq!(zap_key(&pressed("z", primary), false), None);
    assert_eq!(zap_key(&pressed("z", Modifiers::none()), true), None);
    let redo = Modifiers {
        shift: true,
        ..primary
    };
    assert_eq!(zap_key(&pressed("z", redo), true), None);
}

fn boosted(css: &str) -> SiteBoost {
    SiteBoost {
        css: css.into(),
        ..SiteBoost::default()
    }
}

fn save(browser: &Browser, cx: &mut TestAppContext, origin: &str, css: &str) {
    let profile = browser
        .state()
        .tab(browser.active().as_str())
        .unwrap()
        .profile_id
        .clone();
    browser.act(
        cx,
        Action::Boost(BoostEdit {
            profile,
            origin: origin.into(),
            boost: Some(boosted(css)),
        }),
    );
}

fn saved_css(browser: &Browser, url: &str) -> Option<String> {
    let state = browser.state();
    let tab = state.tab(browser.active().as_str()).unwrap();
    let profile = state.engine_profile(&tab.profile_id);
    state
        .boosts
        .get(&profile, url)
        .map(|boost| boost.css.clone())
}

#[gpui::test]
fn the_code_editor_follows_its_tab_to_another_site(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    save(&browser, cx, "https://one.example", "one{}");
    save(&browser, cx, "https://two.example", "two{}");
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        view.boost_msg(BoostMsg::SetTray(BoostTray::Code), window, cx);
        assert_eq!(view.boosts.code_input.read(cx).text(), "one{}");
    });
    browser.update_page(
        cx,
        &browser.active(),
        PageUpdate {
            url: Some("https://two.example/".into()),
            ..PageUpdate::default()
        },
    );
    browser.update(cx, |view, _, cx| {
        assert_eq!(view.boosts.code_input.read(cx).text(), "two{}");
    });
    assert_eq!(
        saved_css(&browser, "https://two.example/").as_deref(),
        Some("two{}")
    );
    assert_eq!(
        saved_css(&browser, "https://one.example/").as_deref(),
        Some("one{}")
    );
}

#[gpui::test]
fn the_toggle_command_acts_on_the_active_tab_not_the_one_with_the_dock(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    save(&browser, cx, "https://one.example", "one{}");
    browser.update(cx, |view, window, cx| view.boost_open_command(window, cx));
    browser.new_tab(cx, "https://two.example/");
    save(&browser, cx, "https://two.example", "two{}");
    browser.update(cx, |view, window, cx| view.boost_toggle_command(window, cx));
    let state = browser.state();
    let tab = state.tab(browser.active().as_str()).unwrap();
    let profile = state.engine_profile(&tab.profile_id);
    let on = |url: &str| state.boosts.get(&profile, url).unwrap().enabled;
    assert!(on("https://one.example/"));
    assert!(!on("https://two.example/"));
}
