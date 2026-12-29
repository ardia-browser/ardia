use super::*;
use crate::profile_theme::command_bar::ink_contrast;
use crate::theme_file::{base_theme_here, parse_theme_file};
use serde_json::json;

fn blue_black() -> Arc<ProfileTheme> {
    Arc::new(
        ProfileTheme::sanitize(&json!({
            "stops": [
                {"x": 0.2, "y": 0.3, "color": {"r": 0.1, "g": 0.25, "b": 0.85, "a": 1}},
                {"x": 0.8, "y": 0.7, "color": {"r": 0.02, "g": 0.03, "b": 0.08, "a": 1}}
            ],
            "intensity": 0.7, "mode": "auto"
        }))
        .unwrap(),
    )
}

fn pale_green() -> Arc<ProfileTheme> {
    Arc::new(
        ProfileTheme::sanitize(&json!({
            "stops": [{"x": 0.5, "y": 0.5, "color": {"r": 0.239, "g": 0.741, "b": 0.471, "a": 1}}],
            "intensity": 1, "translucency": 0, "mode": "dark"
        }))
        .unwrap(),
    )
}

fn every_theme_kind() -> Vec<(String, Theme)> {
    let mut kinds = Vec::new();
    for dark in [true, false] {
        for color in ProfileColor::ALL {
            let preset = Theme::preset(ThemeFamily::Preset(color), dark);
            kinds.push((format!("{color:?} dark={dark}"), preset.clone()));
            kinds.push((
                format!("{color:?} dark={dark} high contrast"),
                preset.high_contrast(),
            ));
        }
        for (name, look) in [("blue-black", blue_black()), ("pale green", pale_green())] {
            for source in [LookSource::Own, LookSource::App] {
                for adaptive in [true, false] {
                    let custom = Theme::custom(&look, ProfileColor::Plum, dark, source, adaptive);
                    let label = format!("{name} {source:?} adaptive={adaptive} dark={dark}");
                    kinds.push((format!("{label} sidebar ink"), custom.sidebar_ink()));
                    kinds.push((format!("{label} tinted"), custom.tinted()));
                    kinds.push((format!("{label} high contrast"), custom.high_contrast()));
                    kinds.push((label, custom));
                }
            }
        }
    }
    kinds.push(("incognito".into(), Theme::incognito()));
    kinds
}

const DARK_INK: &str = "#4A4FD8";
const LIGHT_INK: &str = "#D84A8F";

fn file_setting(roles: &[&str]) -> Option<crate::theme_file::ThemeRoles> {
    let side = |color: &str| {
        roles
            .iter()
            .map(|role| ((*role).to_owned(), json!(color)))
            .collect::<serde_json::Map<_, _>>()
    };
    let text = json!({"dark": side(DARK_INK), "light": side(LIGHT_INK)}).to_string();
    let parsed = parse_theme_file("t.json", &text);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    parsed.roles
}

fn wanted(theme: &Theme) -> String {
    if theme.roles.dark {
        DARK_INK
    } else {
        LIGHT_INK
    }
    .to_owned()
}

type Painted = fn(&Theme) -> RgbaColor;

const COMMAND_BAR_PAINTS: [(&str, &str, Painted); 5] = [
    (
        "commandBarSelected",
        "selected row",
        Theme::command_bar_selected,
    ),
    ("commandBarHover", "hovered row", |t| {
        t.roles.command_bar_hover
    }),
    ("ntpBarSolid", "panel", |t| t.roles.ntp_bar_solid),
    ("panel", "panel", |t| t.roles.ntp_bar_solid),
    ("ntpBarBorder", "panel border", |t| t.roles.ntp_bar_border),
];

#[test]
fn every_command_bar_paint_follows_its_theme_file_role_in_every_kind_of_theme() {
    for (role, paint, painted) in COMMAND_BAR_PAINTS {
        let _here = base_theme_here(file_setting(&[role]));
        for (kind, theme) in every_theme_kind() {
            assert_eq!(
                painted(&theme).to_hex(),
                wanted(&theme),
                "{role} sets the command bar's {paint} for {kind}"
            );
        }
    }
}

#[test]
fn a_theme_that_sets_both_panel_and_ntp_bar_solid_paints_the_command_bar_with_ntp_bar_solid() {
    let text = json!({
        "dark": {"panel": "#1E1E1F", "ntpBarSolid": "#101820"},
        "light": {"panel": "#F4F4F5", "ntpBarSolid": "#E0E8F0"}
    })
    .to_string();
    let _here = base_theme_here(parse_theme_file("t.json", &text).roles);
    for (kind, theme) in every_theme_kind() {
        let want = if theme.roles.dark {
            "#101820"
        } else {
            "#E0E8F0"
        };
        assert_eq!(theme.roles.ntp_bar_solid.to_hex(), want, "{kind}");
        let panel = if theme.roles.dark {
            "#1E1E1F"
        } else {
            "#F4F4F5"
        };
        assert_eq!(theme.roles.panel.to_hex(), panel, "{kind}");
    }
}

#[test]
fn a_full_theme_file_with_the_stock_ntp_bar_solid_still_paints_the_command_bar_with_its_panel() {
    let stock = |dark: bool| tokens::roles(dark).ntp_bar_solid.to_hex();
    let text = json!({
        "dark": {"panel": "#1E1E1F", "ntpBarSolid": stock(true), "commandBarSelected": "#4A4FD8"},
        "light": {"panel": "#F4F4F5", "ntpBarSolid": stock(false)}
    })
    .to_string();
    let _here = base_theme_here(parse_theme_file("t.json", &text).roles);
    let dark = Theme::custom(
        &blue_black(),
        ProfileColor::Plum,
        true,
        LookSource::App,
        true,
    );
    assert_eq!(dark.roles.ntp_bar_solid.to_hex(), "#1E1E1F");
    assert_eq!(dark.command_bar_selected().to_hex(), "#4A4FD8");
    let light = Theme::preset(ThemeFamily::Preset(ProfileColor::Plum), false);
    assert_eq!(light.roles.ntp_bar_solid.to_hex(), "#F4F4F5");
}

#[test]
fn the_command_bar_keeps_the_stock_panel_and_visible_profile_tints() {
    let _here = base_theme_here(None);
    for (kind, theme) in every_theme_kind() {
        let stock = tokens::roles(theme.roles.dark);
        assert_eq!(theme.roles.ntp_bar_solid, stock.ntp_bar_solid, "{kind}");
        let want = match theme.power_up_color {
            Some(color) => color.with_alpha(
                color.a
                    * if theme.roles.dark {
                        tokens::COMMAND_BAR_POWER_UP_ALPHA_DARK
                    } else {
                        tokens::COMMAND_BAR_POWER_UP_ALPHA_LIGHT
                    },
            ),
            None => stock.command_bar_selected,
        };
        let panel = [stock.ntp_bar_solid];
        let selected = theme.command_bar_selected();
        assert!(
            selection_lightness_delta(selected, &panel) >= MIN_SELECTION_LIGHTNESS,
            "{kind}"
        );
        if selection_lightness_delta(want, &panel) >= MIN_SELECTION_LIGHTNESS {
            assert_eq!(selected, want, "{kind}");
        }
    }
}

#[test]
fn the_command_bar_selects_with_the_profile_colour_and_readable_ink() {
    let _here = base_theme_here(None);
    for (kind, theme) in every_theme_kind() {
        let stock = tokens::roles(theme.roles.dark);
        assert_eq!(theme.roles.ntp_bar_solid, stock.ntp_bar_solid, "{kind}");
        let panel = [stock.ntp_bar_solid];
        let (fill, ink) = theme.command_bar_selection();
        assert!(
            selection_lightness_delta(fill, &panel) >= MIN_SELECTION_LIGHTNESS,
            "{kind}"
        );
        if theme.roles.command_bar_selected == stock.command_bar_selected {
            assert!(fill.is_opaque(), "{kind}");
            assert!(
                ink_contrast(ink, fill) >= tokens::COMMAND_BAR_SELECTED_TEXT_CONTRAST,
                "{kind}: {} on {}",
                ink.to_hex(),
                fill.to_hex()
            );
        }
    }
}

#[test]
fn a_light_profile_colour_takes_dark_ink_and_a_mid_one_deepens_for_white() {
    let _here = base_theme_here(None);
    let mut theme = Theme::preset(ThemeFamily::Preset(ProfileColor::Plum), false);
    let rows = [
        (
            RgbaColor::hex(0xF5D547),
            tokens::COMMAND_BAR_SELECTED_DARK_INK,
            true,
        ),
        (RgbaColor::hex(0x4691C3), RgbaColor::WHITE, false),
        (RgbaColor::hex(0xB5556B), RgbaColor::WHITE, true),
        (RgbaColor::hex(0x202A6B), RgbaColor::WHITE, true),
    ];
    for (accent, want_ink, kept) in rows {
        theme.power_up_color = Some(accent);
        let (fill, ink) = theme.command_bar_selection();
        assert_eq!(ink, want_ink, "{}", accent.to_hex());
        assert_eq!(
            fill == accent,
            kept,
            "{} became {}",
            accent.to_hex(),
            fill.to_hex()
        );
        assert!(ink_contrast(ink, fill) >= tokens::COMMAND_BAR_SELECTED_TEXT_CONTRAST);
    }
}

#[test]
fn the_selected_row_stands_apart_from_any_themed_panel_with_readable_ink() {
    let _here = base_theme_here(None);
    let shades = || {
        (0..=255u32)
            .step_by(8)
            .map(|v| RgbaColor::hex(v * 0x010101))
    };
    for dark in [false, true] {
        let mut theme = Theme::preset(ThemeFamily::Preset(ProfileColor::Plum), dark);
        for panel in shades() {
            theme.roles.ntp_bar_solid = panel;
            for accent in shades().chain([0x4691C3, 0xB5556B, 0xF5D547].map(RgbaColor::hex)) {
                theme.power_up_color = Some(accent);
                let (fill, ink) = theme.command_bar_selection();
                let pair = format!("{} on {}, dark {dark}", accent.to_hex(), panel.to_hex());
                let apart = selection_lightness_delta(fill, &[panel]);
                assert!(apart >= MIN_SELECTION_LIGHTNESS, "{pair}: {apart}");
                let contrast = ink_contrast(ink, fill);
                let wanted = tokens::COMMAND_BAR_SELECTED_TEXT_CONTRAST;
                assert!(contrast >= wanted, "{pair}: {contrast}");
            }
        }
    }
}

#[test]
fn a_profile_tint_that_matches_the_command_panel_still_shows_the_selected_row() {
    let _here = base_theme_here(None);
    for dark in [true, false] {
        let mut theme = Theme::preset(ThemeFamily::Preset(ProfileColor::Plum), dark);
        let panel = theme.roles.ntp_bar_solid;
        theme.power_up_color = Some(panel);
        assert!(
            selection_lightness_delta(theme.command_bar_selected(), &[panel])
                >= MIN_SELECTION_LIGHTNESS
        );
    }
}

#[test]
fn a_layered_panel_moves_the_command_bar_only_while_the_bar_still_follows_the_panel() {
    let roles = file_setting(&["panel"]).expect("roles");
    let layered = |below| crate::theme_file::layered(below, true, &roles);
    let stock = *tokens::roles(true);
    assert_eq!(layered(stock).ntp_bar_solid.to_hex(), DARK_INK);
    let tracking = ColorRoles {
        panel: RgbaColor::hex(0x1E1E1F),
        ntp_bar_solid: RgbaColor::hex(0x1E1E1F),
        ..stock
    };
    assert_eq!(layered(tracking).ntp_bar_solid.to_hex(), DARK_INK);
    let see_through = parse_theme_file(
        "t.json",
        r##"{"dark":{"panel":"#2E344080"},"light":{"panel":"#FFFFFF40"}}"##,
    )
    .roles
    .expect("roles");
    for dark in [true, false] {
        let stock = *tokens::roles(dark);
        let themed = crate::theme_file::layered(stock, dark, &see_through);
        assert_eq!(
            themed.ntp_bar_solid.a, 1.0,
            "a translucent panel still gives the command bar a solid surface (dark={dark})"
        );
        assert_eq!(
            themed.ntp_bar_solid,
            themed.panel.over(stock.ntp_bar_solid),
            "the bar shows the panel over the stock surface (dark={dark})"
        );
        let over_it = crate::theme_file::layered(themed, dark, &roles);
        assert_eq!(
            over_it.ntp_bar_solid.to_hex(),
            if dark { DARK_INK } else { LIGHT_INK },
            "a later layer's panel still moves a bar that follows a translucent panel (dark={dark})"
        );
    }
    let untouched =
        crate::theme_file::layered(stock, true, &crate::theme_file::ThemeRoles::default());
    assert_eq!(untouched, stock);
}

fn plugin_setting(dark: &str, light: &str) -> crate::plugin_overlay::Overlay {
    let text = json!({"dark": {"panel": dark}, "light": {"panel": light}}).to_string();
    crate::plugin_overlay::Overlay {
        roles: parse_theme_file("p.json", &text).roles.expect("roles"),
        ..Default::default()
    }
}

#[test]
fn a_plugin_panel_keeps_a_theme_files_chosen_ntp_bar_solid_even_when_it_matches_the_panel() {
    let text = json!({
        "dark": {"panel": "#101820", "ntpBarSolid": "#101820"},
        "light": {"panel": "#E0E8F0", "ntpBarSolid": "#E0E8F0"}
    })
    .to_string();
    let _here = base_theme_here(parse_theme_file("t.json", &text).roles);
    let plugin = plugin_setting("#303030", "#C0C0C0");
    for (dark, chosen, panel) in [(true, "#101820", "#303030"), (false, "#E0E8F0", "#C0C0C0")] {
        let roles = plugin.roles_for(dark, crate::theme_file::base_roles(dark));
        assert_eq!(roles.panel.to_hex(), panel, "dark={dark}");
        assert_eq!(
            roles.ntp_bar_solid.to_hex(),
            chosen,
            "the theme file chose the command bar's colour, so a plugin's panel leaves it (dark={dark})"
        );
    }
}

#[test]
fn a_plugin_panel_moves_a_command_bar_the_theme_file_left_to_the_panel() {
    for file in [
        json!({"dark": {"panel": "#101820"}, "light": {"panel": "#E0E8F0"}}),
        json!({
            "dark": {"panel": "#101820", "ntpBarSolid": tokens::roles(true).ntp_bar_solid.to_hex()},
            "light": {"panel": "#E0E8F0", "ntpBarSolid": tokens::roles(false).ntp_bar_solid.to_hex()}
        }),
    ] {
        let _here = base_theme_here(parse_theme_file("t.json", &file.to_string()).roles);
        let plugin = plugin_setting("#303030", "#C0C0C0");
        for (dark, panel) in [(true, "#303030"), (false, "#C0C0C0")] {
            let roles = plugin.roles_for(dark, crate::theme_file::base_roles(dark));
            assert_eq!(roles.ntp_bar_solid.to_hex(), panel, "{file} dark={dark}");
        }
    }
}
