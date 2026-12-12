use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::{Hsla, TestAppContext, VisualTestContext, WindowAppearance};

use super::support::Browser;
use crate::UiHost as _;
use crate::mock::MockUiHost;

fn follow_system_appearance(host: &MockUiHost) {
    host.dispatch(Action::UpdateSettings {
        patch: SettingsPatch::new().set("appearance", "auto"),
        from_sync: false,
    });
}

fn bar_text_against_theme(browser: &Browser, cx: &mut TestAppContext) -> (bool, Hsla, Hsla) {
    browser
        .handle
        .read_with(cx, |view, app| {
            assert!(view.panel.is_open(), "the command bar is open");
            let wanted = crate::omnibox::view::field_style(&view.look, view.panel.variant);
            (
                view.look.dark,
                view.panel.input.read(app).style().text,
                wanted.text,
            )
        })
        .expect("the window is open")
}

#[gpui::test]
fn the_command_bar_text_follows_a_dark_appearance_reported_after_it_opened(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open_with(cx, follow_system_appearance);
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    let (dark, typed, _) = bar_text_against_theme(&browser, cx);
    assert!(
        !dark,
        "the window starts light, as Linux does before the portal answers"
    );
    let light_text = typed;

    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_appearance_change(WindowAppearance::Dark);
    visual.run_until_parked();
    browser.typed(cx, "dark query");

    let (dark, typed, wanted) = bar_text_against_theme(&browser, cx);
    assert!(dark, "the look follows the dark appearance");
    assert_ne!(
        typed, light_text,
        "the typed text left the light theme's colour"
    );
    assert_eq!(
        typed, wanted,
        "the typed text takes the dark theme's text colour"
    );
}

fn selected_row_fill(browser: &Browser, cx: &mut TestAppContext) -> Hsla {
    let bounds = browser
        .bounds(cx, "suggestion-0")
        .expect("the first suggestion is laid out");
    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.run_until_parked();
    let (quads, scale) = browser
        .handle
        .update(cx, |_, window, _| {
            (window.painted_quads(), window.scale_factor())
        })
        .expect("open");
    let near = |a: gpui::ScaledPixels, b: gpui::Pixels| (a.0 / scale - f32::from(b)).abs() < 0.75;
    quads
        .iter()
        .find(|quad| {
            near(quad.bounds.origin.x, bounds.origin.x)
                && near(quad.bounds.origin.y, bounds.origin.y)
                && near(quad.bounds.size.width, bounds.size.width)
                && near(quad.bounds.size.height, bounds.size.height)
        })
        .and_then(|quad| quad.background.as_solid())
        .expect("the selected suggestion paints a fill")
}

#[gpui::test]
fn the_selected_suggestion_takes_a_themes_command_bar_selected_colour(cx: &mut TestAppContext) {
    let chosen = ardia_theme::RgbaColor::hex(0x4A4FD8);
    let _theme =
        ardia_theme::theme_file::base_theme_here(Some(ardia_theme::theme_file::ThemeRoles {
            dark: vec![(
                "commandBarSelected".into(),
                ardia_theme::theme_file::RoleValue::Color(chosen),
            )],
            ..Default::default()
        }));
    let browser = Browser::open_with(cx, |host| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", "dark"),
            from_sync: false,
        });
    });
    browser.redraw(cx);
    browser.keys(cx, "cmd-t");
    browser.typed(cx, "ardia");
    for _ in 0..20 {
        cx.executor().advance_clock(super::support::FRAME);
        cx.run_until_parked();
        browser.redraw(cx);
    }
    let shown = selected_row_fill(&browser, cx);
    let wanted = crate::primitives::theme_bridge::hsla(chosen);
    assert!(
        (shown.h - wanted.h).abs() < 0.01
            && (shown.s - wanted.s).abs() < 0.01
            && (shown.l - wanted.l).abs() < 0.01
            && (shown.a - wanted.a).abs() < 0.01,
        "the selected row paints the theme's commandBarSelected {wanted:?}, not {shown:?}"
    );
}
