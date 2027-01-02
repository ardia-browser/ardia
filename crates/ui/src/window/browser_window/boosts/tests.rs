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

#[gpui::test]
fn every_hidden_item_has_a_chip(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        let (tab, origin, mut boost) = view.active_boost_target().unwrap();
        for n in 0..9 {
            boost
                .push_zap(
                    format!("zap-{n}"),
                    format!("Card {n}"),
                    vec![format!(".c{n}")],
                )
                .unwrap();
        }
        view.save_boost(tab.profile_id, origin, boost, window, cx);
        view.boosts.tray = BoostTray::Zap;
    });
    browser.redraw(cx);
    for n in 0..9 {
        let chip: &'static str = Box::leak(format!("boost-ghost-wrap:zap-{n}").into_boxed_str());
        assert!(browser.bounds(cx, chip).is_some(), "{chip}");
    }
}

#[gpui::test]
fn a_boost_too_large_to_save_says_so_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    let full = "a".repeat(60_000);
    for n in 0..17 {
        let (css, js) = (full.clone(), full.clone());
        browser.update(cx, |view, window, cx| {
            let (tab, _, mut boost) = view.active_boost_target().unwrap();
            (boost.css, boost.js) = (css, js);
            view.save_boost(
                tab.profile_id,
                format!("https://s{n}.example"),
                boost,
                window,
                cx,
            );
        });
    }
    browser.update(cx, |view, window, cx| {
        assert!(!view.boosts.refused);
        for _ in 0..2 {
            let (tab, origin, mut boost) = view.active_boost_target().unwrap();
            (boost.css, boost.js) = (full.clone(), full.clone());
            assert!(!view.save_boost(tab.profile_id, origin, boost, window, cx));
        }
    });
    let state = browser.state();
    let shown = state.window(browser.window.as_str()).unwrap();
    let toasts = crate::popovers::toast::shown_toasts(&state, shown)
        .filter(|toast| toast.message.contains("too large"))
        .count();
    assert_eq!(toasts, 1);
}

#[gpui::test]
fn code_saved_in_another_window_replaces_what_the_editor_shows(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    save(&browser, cx, "https://one.example", "old{}");
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        view.boost_msg(BoostMsg::SetTray(BoostTray::Code), window, cx);
    });
    save(&browser, cx, "https://one.example", "new{}");
    browser.update(cx, |view, _, cx| {
        assert_eq!(view.boosts.code_input.read(cx).text(), "new{}");
    });
}

#[gpui::test]
fn opening_boosts_again_ends_a_running_zap(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    let tab = browser.active();
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        view.boost_msg(BoostMsg::SetTray(BoostTray::Zap), window, cx);
        view.boost_msg(BoostMsg::Open(tab.clone()), window, cx);
    });
    let stopped = crate::mock::HostCall::Boost(BoostCommand::StopZap(tab));
    assert!(browser.host.calls().contains(&stopped));
}

#[gpui::test]
fn the_arrows_beside_the_colors_step_through_presets(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    browser.update(cx, |view, window, cx| view.boost_open_command(window, cx));
    browser.redraw(cx);
    browser.click(cx, "next-color");
    let state = browser.state();
    let tab = state.tab(browser.active().as_str()).unwrap();
    let profile = state.engine_profile(&tab.profile_id);
    let saved = state.boosts.get(&profile, "https://one.example").unwrap();
    assert!(saved.theme.is_some());
}

#[gpui::test]
fn code_past_the_limit_is_refused_and_the_editor_shows_what_is_saved(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    let full = "a".repeat(MAX_CODE_BYTES);
    save(&browser, cx, "https://one.example", &full);
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        view.boost_msg(BoostMsg::SetTray(BoostTray::Code), window, cx);
        let target = view.active_boost_target().unwrap();
        view.save_code(target, format!("{full}b"), window, cx);
        assert_eq!(view.boosts.code_input.read(cx).text(), full);
        view.boost_msg(BoostMsg::InsertSnippet(0), window, cx);
        assert_eq!(view.boosts.code_input.read(cx).text(), full);
        assert!(view.boosts.refused);
        let caret = text_input::text_field_style(&view.look);
        assert!(*view.boosts.code_input.read(cx).style() == caret);
        view.boost_msg(BoostMsg::Close, window, cx);
        assert!(!view.boosts.refused, "the next refusal says why again");
    });
    assert_eq!(saved_css(&browser, "https://one.example/"), Some(full));
}

#[gpui::test]
fn a_theme_drag_that_outlives_its_site_changes_nothing(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://two.example/");
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        let (tab, origin, boost) = view.active_boost_target().unwrap();
        let profile = view.state.engine_profile(&tab.profile_id);
        let theme = active_theme_or_default(&boost);
        let left = theme_subject(&profile, "https://one.example");
        view.boost_msg(BoostMsg::SetTheme(left, theme.clone()), window, cx);
        assert!(view.active_boost_target().unwrap().2.theme.is_none());
        let here = theme_subject(&profile, &origin);
        view.boost_msg(BoostMsg::SetTheme(here, theme), window, cx);
        assert!(view.active_boost_target().unwrap().2.theme.is_some());
    });
}

#[gpui::test]
fn zap_leaves_its_keys_to_a_dialog_in_front(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    let steps = || {
        let calls = browser.host.calls();
        calls
            .iter()
            .filter(|call| {
                matches!(
                    call,
                    crate::mock::HostCall::Boost(BoostCommand::SetZapIntensity { .. })
                )
            })
            .count()
    };
    let zapping = |cx: &mut TestAppContext, asks: bool| {
        browser.update(cx, |view, window, cx| {
            if view.boosts.open_tab.is_none() {
                view.boost_open_command(window, cx);
            }
            view.boosts.tray = BoostTray::Zap;
            view.confirm_close = asks
                .then(|| crate::window::close_question::CloseQuestion::begin(None))
                .flatten();
            assert_eq!(view.confirm_close.is_some(), asks);
        });
        browser.keys(cx, "]");
    };
    zapping(cx, false);
    assert_eq!(steps(), 1, "Zap takes the key");
    zapping(cx, true);
    assert_eq!(steps(), 1, "the dialog keeps the key");
}

#[gpui::test]
fn the_dock_and_zap_end_when_their_tab_leaves_the_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://one.example/");
    let tab = browser.active();
    browser.new_tab(cx, "https://two.example/");
    browser.activate_tab(cx, &tab);
    browser.update(cx, |view, window, cx| {
        view.boost_open_command(window, cx);
        view.boost_msg(BoostMsg::SetTray(BoostTray::Zap), window, cx);
    });
    browser.act(
        cx,
        Action::TearOffTabs {
            tabs: vec![tab.clone()],
            frame: None,
        },
    );
    browser.update(cx, |view, _, _| assert!(view.boosts.open_tab.is_none()));
    let stopped = crate::mock::HostCall::Boost(BoostCommand::StopZap(tab));
    assert!(browser.host.calls().contains(&stopped));
}
