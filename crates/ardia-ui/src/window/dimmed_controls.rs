use ardia_state::shortcuts::Platform;
use ardia_theme::RgbaColor;
use ardia_theme::layout::lights;
use gpui::{AnyElement, Hsla, IntoElement, Styled, div};

use crate::primitives::theme_bridge::{TRAFFIC_LIGHT_BUTTON, hsla};
use crate::scale::px;
use crate::window::layout::Rect;

pub const DISC: f32 = 12.0;
pub const HOVER_SLACK: f32 = 6.0;
pub const LIGHT_COUNT: usize = 3;
const ROLE: &str = "windowControlsDimmed";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimmedControls {
    pub first: [f32; 2],
    pub color: RgbaColor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimInput {
    pub platform: Platform,
    pub full_screen: bool,
    pub lights: Option<[f32; 2]>,
    pub dark: bool,
}

pub fn themed_dim(dark: bool) -> Option<RgbaColor> {
    ardia_theme::theme_file::themed_role_for(ROLE, dark)
        .then(|| ardia_theme::theme_file::base_roles(dark).window_controls_dimmed)
        .filter(|color| color.a > 0.0)
}

pub fn dimmed_controls(input: DimInput) -> Option<DimmedControls> {
    if input.platform != Platform::Mac || input.full_screen {
        return None;
    }
    let first = input.lights?;
    let color = themed_dim(input.dark)?;
    Some(DimmedControls { first, color })
}

pub fn hover_rect(first: [f32; 2]) -> Rect {
    let half = TRAFFIC_LIGHT_BUTTON / 2.0 + HOVER_SLACK;
    let span = (LIGHT_COUNT - 1) as f32 * lights::SPACING;
    Rect::new(
        first[0] - half,
        first[1] - half,
        span + 2.0 * half,
        2.0 * half,
    )
}

pub fn disc_centers(first: [f32; 2]) -> [[f32; 2]; LIGHT_COUNT] {
    std::array::from_fn(|index| [first[0] + index as f32 * lights::SPACING, first[1]])
}

pub fn tucks_the_lights(dimmed: Option<DimmedControls>, hovered: bool) -> bool {
    dimmed.is_some() && !hovered
}

fn disc(center: [f32; 2], fill: Hsla) -> AnyElement {
    div()
        .absolute()
        .left(px(center[0] - DISC / 2.0))
        .top(px(center[1] - DISC / 2.0))
        .size(px(DISC))
        .rounded(px(DISC / 2.0))
        .bg(fill)
        .into_any_element()
}

pub fn discs(dimmed: DimmedControls) -> Vec<AnyElement> {
    let fill = hsla(dimmed.color);
    disc_centers(dimmed.first)
        .into_iter()
        .map(|center| disc(center, fill))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_theme::theme_file::{base_theme_here, parse_theme_file};

    fn input(platform: Platform, full_screen: bool, dark: bool) -> DimInput {
        DimInput {
            platform,
            full_screen,
            lights: Some([20.0, 24.0]),
            dark,
        }
    }

    fn dimmed_theme() -> Option<ardia_theme::theme_file::ThemeRoles> {
        let file = parse_theme_file(
            "t.json",
            r##"{"light":{"windowControlsDimmed":"#0000001A"},"dark":{"windowControlsDimmed":"#F3F3EA1A"}}"##,
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        file.roles
    }

    #[test]
    fn with_no_theme_the_native_lights_are_never_dimmed() {
        let _here = base_theme_here(None);
        for dark in [false, true] {
            assert_eq!(dimmed_controls(input(Platform::Mac, false, dark)), None);
        }
        assert!(!tucks_the_lights(None, false));
    }

    #[test]
    fn a_theme_that_leaves_the_role_out_keeps_the_native_lights() {
        let file = parse_theme_file("t.json", r##"{"light":{"tabHover":"#0E0F101A"}}"##);
        let _here = base_theme_here(file.roles);
        assert_eq!(dimmed_controls(input(Platform::Mac, false, false)), None);
    }

    #[test]
    fn a_themed_dim_draws_discs_in_each_appearance_colour() {
        let _here = base_theme_here(dimmed_theme());
        let light = dimmed_controls(input(Platform::Mac, false, false)).expect("light dims");
        let dark = dimmed_controls(input(Platform::Mac, false, true)).expect("dark dims");
        assert_eq!(light.color.to_u8(), [0, 0, 0, 26]);
        assert_eq!(dark.color.to_u8(), [243, 243, 234, 26]);
        assert_eq!(light.first, [20.0, 24.0]);
    }

    #[test]
    fn a_dim_themed_in_one_appearance_leaves_the_other_native() {
        let file = parse_theme_file(
            "t.json",
            r##"{"light":{"windowControlsDimmed":"#0000001A"}}"##,
        );
        let _here = base_theme_here(file.roles);
        assert!(dimmed_controls(input(Platform::Mac, false, false)).is_some());
        assert_eq!(dimmed_controls(input(Platform::Mac, false, true)), None);
    }

    #[test]
    fn a_transparent_dim_is_off() {
        let file = parse_theme_file(
            "t.json",
            r##"{"light":{"windowControlsDimmed":"#00000000"}}"##,
        );
        let _here = base_theme_here(file.roles);
        assert_eq!(dimmed_controls(input(Platform::Mac, false, false)), None);
    }

    #[test]
    fn full_screen_hidden_lights_and_drawn_caption_buttons_are_never_dimmed() {
        let _here = base_theme_here(dimmed_theme());
        assert_eq!(dimmed_controls(input(Platform::Mac, true, false)), None);
        assert_eq!(
            dimmed_controls(input(Platform::Windows, false, false)),
            None
        );
        assert_eq!(dimmed_controls(input(Platform::Linux, false, false)), None);
        let tucked = DimInput {
            lights: None,
            ..input(Platform::Mac, false, false)
        };
        assert_eq!(dimmed_controls(tucked), None);
    }

    #[test]
    fn hovering_restores_the_native_lights() {
        let _here = base_theme_here(dimmed_theme());
        let dimmed = dimmed_controls(input(Platform::Mac, false, false));
        assert!(tucks_the_lights(dimmed, false));
        assert!(!tucks_the_lights(dimmed, true));
    }

    #[test]
    fn the_discs_sit_on_the_native_light_centres() {
        assert_eq!(
            disc_centers([20.0, 24.0]),
            [[20.0, 24.0], [43.0, 24.0], [66.0, 24.0]]
        );
    }

    #[test]
    fn the_hover_region_covers_every_light_with_slack() {
        let rect = hover_rect([20.0, 24.0]);
        let reach = TRAFFIC_LIGHT_BUTTON / 2.0 + HOVER_SLACK;
        assert_eq!(rect.x, 20.0 - reach);
        assert_eq!(rect.right(), 66.0 + reach);
        assert_eq!(rect.y, 24.0 - reach);
        assert_eq!(rect.h, 2.0 * reach);
        for center in disc_centers([20.0, 24.0]) {
            assert!(rect.contains(center[0], center[1]));
        }
        assert!(!rect.contains(66.0 + reach + 1.0, 24.0));
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn the_window_dims_its_lights_until_the_pointer_reaches_them(cx: &mut gpui::TestAppContext) {
        use crate::tests::support::Browser;
        use gpui::{Modifiers, VisualTestContext, point};

        let _here = base_theme_here(dimmed_theme());
        let browser = Browser::open(cx);
        browser.redraw(cx);
        let lights = |cx: &mut gpui::TestAppContext| {
            browser
                .view(cx, |view| view.backdrop().lights())
                .expect("placed lights")
        };
        assert!(
            lights(cx).x < gpui::px(-100.),
            "dimmed lights tuck the native buttons"
        );
        let region = browser
            .bounds(cx, "window-controls-hover")
            .expect("a hover region over the lights");
        let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(region.center(), None, Modifiers::none());
        visual.run_until_parked();
        browser.redraw(cx);
        let shown = lights(cx);
        assert!(shown.x > gpui::px(0.), "hover restores the native lights");
        assert!(region.contains(&shown));
        let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_mouse_move(
            point(gpui::px(600.), gpui::px(400.)),
            None,
            Modifiers::none(),
        );
        visual.run_until_parked();
        browser.redraw(cx);
        assert!(lights(cx).x < gpui::px(-100.), "leaving dims them again");
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn an_unthemed_window_keeps_the_native_lights_and_no_hover_region(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::tests::support::Browser;

        let _here = base_theme_here(None);
        let browser = Browser::open(cx);
        browser.redraw(cx);
        let lights = browser
            .view(cx, |view| view.backdrop().lights())
            .expect("placed lights");
        assert!(lights.x > gpui::px(0.));
        assert!(browser.bounds(cx, "window-controls-hover").is_none());
    }
}
