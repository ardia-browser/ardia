use gpui::WindowAppearance;
use state::BrowserState;
use state::persistence::session::{LoadOptions, SessionData};
use theme::color::RgbaColor;
use ui::look::Look;
use ui::primitives::theme_bridge::hsla;

const APPEARANCES: [(WindowAppearance, bool); 2] = [
    (WindowAppearance::Dark, true),
    (WindowAppearance::Light, false),
];

fn state() -> BrowserState {
    BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 0)
}

#[test]
fn a_theme_file_recolours_the_neutral_tab_group_box() {
    const DARK: [&str; 2] = ["#4A4FD840", "#4A4FD8"];
    const LIGHT: [&str; 2] = ["#D84A8F40", "#D84A8F"];
    let layer =
        |inks: [&str; 2]| serde_json::json!({"tabGroupFill": inks[0], "tabGroupStroke": inks[1]});
    let text = serde_json::json!({"dark": layer(DARK), "light": layer(LIGHT)}).to_string();
    let parsed = theme::theme_file::parse_theme_file("custom.json", &text);
    assert_eq!(parsed.problems, Vec::<String>::new());
    let _theme = theme::theme_file::base_theme_here(parsed.roles);
    let state = state();
    for (appearance, dark) in APPEARANCES {
        let look = Look::new(&state, "missing", appearance);
        let given = if dark { DARK } else { LIGHT };
        assert_eq!(
            [look.p.group_box, look.p.group_stroke],
            given.map(|ink| hsla(RgbaColor::parse(ink).expect("a colour"))),
            "dark {dark}"
        );
    }
}

#[test]
fn without_a_theme_file_the_neutral_tab_group_box_keeps_its_stock_wash() {
    let _theme = theme::theme_file::base_theme_here(None);
    let state = state();
    for (appearance, dark) in APPEARANCES {
        let look = Look::new(&state, "missing", appearance);
        let stock = if dark {
            [RgbaColor::white(0.1), RgbaColor::white(0.1)]
        } else {
            [RgbaColor::black(0.05), RgbaColor::black(0.1)]
        };
        assert_eq!(
            [look.p.group_box, look.p.group_stroke],
            stock.map(hsla),
            "dark {dark}"
        );
    }
}
