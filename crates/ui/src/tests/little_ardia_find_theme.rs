use gpui::{Hsla, TestAppContext, VisualTestContext, WindowAppearance, WindowHandle};
use state::Action;
use state::settings::SettingsPatch;
use theme::RgbaColor;
use theme::theme_file::{BaseThemeHere, base_theme_here, parse_theme_file};

use super::little_ardia_counts::little_ardia;
use crate::UiHost as _;
use crate::host_data::HostTopics;
use crate::little_ardia::LittleArdiaWindowView;
use crate::mock::MockUiHost;
use crate::msg::FindMsg;
use crate::primitives::text_input::InputStyle;
use crate::primitives::theme_bridge::hsla;

type Ink = (Hsla, Hsla);

const TEXT: u32 = 0xFF8800;
const PLACEHOLDER: u32 = 0x22AA66;

fn ink(style: &InputStyle) -> Ink {
    (style.text, style.placeholder)
}

fn find_and_replace_inks(
    handle: WindowHandle<LittleArdiaWindowView>,
    cx: &mut TestAppContext,
) -> [Ink; 2] {
    handle
        .read_with(cx, |view, cx| {
            [&view.find.input, &view.find.replace].map(|field| ink(field.read(cx).style()))
        })
        .expect("little ardia")
}

fn look_ink(handle: WindowHandle<LittleArdiaWindowView>, cx: &mut TestAppContext) -> Ink {
    handle
        .read_with(cx, |view, _| {
            (view.look.p.command_text, view.look.p.command_placeholder)
        })
        .expect("little ardia")
}

fn open_find_and_replace(handle: WindowHandle<LittleArdiaWindowView>, cx: &mut TestAppContext) {
    handle
        .update(cx, |view, window, cx| {
            view.find(FindMsg::OpenReplace, window, cx)
        })
        .expect("little ardia");
    cx.run_until_parked();
}

fn save_theme_file(host: &MockUiHost, cx: &mut TestAppContext) -> BaseThemeHere {
    let colors = serde_json::json!({
        "textPrimary": RgbaColor::hex(TEXT).to_hex(),
        "placeholder": RgbaColor::hex(PLACEHOLDER).to_hex()
    });
    let text = serde_json::json!({"light": colors, "dark": colors}).to_string();
    let file = parse_theme_file("edited.json", &text);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let saved = base_theme_here(file.roles);
    host.signal().emit(HostTopics::PLUGINS);
    cx.run_until_parked();
    saved
}

#[gpui::test]
fn an_appearance_switch_recolors_little_ardias_open_find_fields(cx: &mut TestAppContext) {
    let _theme = base_theme_here(None);
    let host = MockUiHost::fresh();
    host.dispatch(Action::UpdateSettings {
        patch: SettingsPatch::new().set("appearance", "auto"),
        from_sync: false,
    });
    let (handle, _) = little_ardia(cx, &host, false);
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.simulate_appearance_change(WindowAppearance::Dark);
    cx.run_until_parked();
    open_find_and_replace(handle, cx);
    let dark = look_ink(handle, cx);
    assert_eq!(find_and_replace_inks(handle, cx), [dark, dark]);

    visual.simulate_appearance_change(WindowAppearance::Light);
    cx.run_until_parked();

    let light = look_ink(handle, cx);
    assert_ne!(light, dark, "the window took the light look");
    assert_eq!(
        find_and_replace_inks(handle, cx),
        [light, light],
        "the open find and replace fields take the light ink"
    );
}

#[gpui::test]
fn a_theme_file_edit_recolors_little_ardias_open_find_fields(cx: &mut TestAppContext) {
    let _theme = base_theme_here(None);
    let host = MockUiHost::fresh();
    let (handle, _) = little_ardia(cx, &host, false);
    open_find_and_replace(handle, cx);
    let stock = look_ink(handle, cx);
    assert_eq!(find_and_replace_inks(handle, cx), [stock, stock]);

    let _saved = save_theme_file(&host, cx);

    let edited = (
        hsla(RgbaColor::hex(TEXT)),
        hsla(RgbaColor::hex(PLACEHOLDER)),
    );
    assert_eq!(
        find_and_replace_inks(handle, cx),
        [edited, edited],
        "the open find and replace fields take the theme file's ink"
    );
    assert_eq!(look_ink(handle, cx), edited);
}

#[gpui::test]
fn a_theme_file_edit_recolors_little_ardias_open_command_bar(cx: &mut TestAppContext) {
    let _theme = base_theme_here(None);
    let host = MockUiHost::fresh();
    let (handle, _) = little_ardia(cx, &host, false);
    cx.simulate_keystrokes(handle.into(), &super::support::chord("cmd-l"));
    cx.run_until_parked();
    assert!(
        handle
            .read_with(cx, |view, _| view.panel.is_open())
            .expect("little ardia"),
        "the command bar is open"
    );

    let _saved = save_theme_file(&host, cx);

    let edited = (
        hsla(RgbaColor::hex(TEXT)),
        hsla(RgbaColor::hex(PLACEHOLDER)),
    );
    assert_eq!(
        handle
            .read_with(cx, |view, cx| ink(view.panel.input.read(cx).style()))
            .expect("little ardia"),
        edited,
        "the open command bar takes the theme file's ink"
    );
}
