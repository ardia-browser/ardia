use ardia_theme::theme_look::{self, ProfileTitle};

use crate::sidebar::FieldButtons;

pub const LISTED_PLACEHOLDER: &str = "Search or Enter URL…";
pub const SEARCH_GLYPH: f32 = 13.0;
pub const SEARCH_GLYPH_GAP: f32 = 10.0;

pub fn space_title_listed() -> bool {
    theme_look::layout_options().profile_title == ProfileTitle::List
}

pub fn field_controls_at_rest() -> bool {
    theme_look::layout_options().field_controls == theme_look::FieldControls::Always
}

pub fn field_search_glyph() -> bool {
    theme_look::layout_options().search_glyph
}

pub fn selected_row_close() -> bool {
    theme_look::layout_options().tab_close_button == theme_look::TabCloseButton::Selected
}

pub fn quiet_field_host() -> bool {
    theme_look::layout_options().field_host == theme_look::FieldHost::Quiet
}

pub fn solid_space_divider() -> bool {
    theme_look::layout_options().space_divider == theme_look::SpaceDivider::Solid
}

pub fn field_text_left() -> f32 {
    ardia_theme::layout::sidebar::field_text_left_or(crate::sidebar::FIELD_TEXT_ALONE)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileShadow {
    pub color: ardia_theme::RgbaColor,
    pub blur: f32,
    pub y: f32,
}

pub fn selected_tile_shadow(roles: &ardia_theme::tokens::ColorRoles) -> Option<TileShadow> {
    Some(TileShadow {
        color: roles.pinned_selected_shadow,
        blur: roles.pinned_selected_shadow_blur,
        y: roles.pinned_selected_shadow_y,
    })
}

pub fn field_host_ink(
    quiet: bool,
    text: gpui::Hsla,
    secondary: gpui::Hsla,
) -> (gpui::FontWeight, gpui::Hsla) {
    if quiet {
        (gpui::FontWeight::NORMAL, secondary)
    } else {
        (gpui::FontWeight::MEDIUM, text)
    }
}

pub fn tile_shadow(shadow: Option<TileShadow>) -> Option<gpui::BoxShadow> {
    let shadow = shadow?;
    let usable = shadow.color.a > 0.0
        && shadow.blur.is_finite()
        && shadow.y.is_finite()
        && shadow.blur >= 0.0;
    usable.then(|| {
        crate::primitives::controls::shadow(
            crate::primitives::theme_bridge::hsla(shadow.color),
            shadow.y.clamp(-8.0, 8.0),
            shadow.blur.min(24.0),
        )
    })
}

pub fn field_rest_fill(quiet: bool, resting: gpui::Hsla, pill: gpui::Hsla) -> gpui::Hsla {
    if quiet { pill } else { resting }
}

pub fn vivid_space_icon() -> bool {
    theme_look::layout_options().space_icon == theme_look::SpaceIcon::Vivid
}

pub fn space_icon_ink(
    c: &crate::window::chrome::Chrome,
    profile: &ardia_state::ProfileId,
) -> gpui::Hsla {
    if !vivid_space_icon() || c.window.kind == ardia_state::windows::WindowKind::Incognito {
        return c.p.profile_name;
    }
    c.state
        .profile(profile.as_str())
        .map_or(c.p.profile_name, |found| {
            crate::primitives::theme_bridge::hsla(ardia_theme::profile_icon_color(
                found.look(),
                c.look.dark,
                true,
            ))
        })
}

pub fn search_glyph_room() -> f32 {
    if field_search_glyph() {
        SEARCH_GLYPH + SEARCH_GLYPH_GAP
    } else {
        0.0
    }
}

pub fn placeholder_follows_space_title() -> &'static str {
    if space_title_listed() {
        LISTED_PLACEHOLDER
    } else {
        crate::sidebar::FIELD_PLACEHOLDER
    }
}

pub fn footer_slot_follows_space_title() -> bool {
    space_title_listed()
}

pub fn new_tab_menu_on_hover_follows_space_title() -> bool {
    space_title_listed()
}

pub fn field_buttons_at_rest(insecure: bool) -> FieldButtons {
    FieldButtons {
        leading: insecure,
        page: true,
        site_controls: !insecure,
    }
}

pub fn close_at_rest(selected: bool, renaming: bool, wanted: bool) -> bool {
    wanted && selected && !renaming
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_no_theme_nothing_changes() {
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let seen = (
            space_title_listed(),
            field_controls_at_rest(),
            field_search_glyph(),
            selected_row_close(),
            footer_slot_follows_space_title(),
            new_tab_menu_on_hover_follows_space_title(),
            placeholder_follows_space_title(),
        );
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(
            seen,
            (
                false,
                false,
                false,
                false,
                false,
                false,
                crate::sidebar::FIELD_PLACEHOLDER
            )
        );
    }

    #[test]
    fn a_quiet_host_reads_regular_and_secondary_and_a_strong_one_stays_todays() {
        let (text, secondary) = (gpui::black(), gpui::white());
        assert_eq!(
            field_host_ink(false, text, secondary),
            (gpui::FontWeight::MEDIUM, text)
        );
        assert_eq!(
            field_host_ink(true, text, secondary),
            (gpui::FontWeight::NORMAL, secondary)
        );
    }

    #[test]
    fn a_quiet_field_rests_on_the_url_pill_and_a_strong_one_on_todays_fill() {
        let (resting, pill) = (gpui::red(), gpui::blue());
        assert_eq!(field_rest_fill(false, resting, pill), resting);
        assert_eq!(field_rest_fill(true, resting, pill), pill);
    }

    #[test]
    fn a_tile_shadow_needs_a_visible_colour_and_stays_bounded() {
        let shadow = |a: f32, blur: f32, y: f32| TileShadow {
            color: ardia_theme::RgbaColor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a,
            },
            blur,
            y,
        };
        assert!(tile_shadow(None).is_none());
        assert!(tile_shadow(Some(shadow(0.0, 4.0, 2.0))).is_none());
        assert!(tile_shadow(Some(shadow(0.15, f32::NAN, 2.0))).is_none());
        assert!(tile_shadow(Some(shadow(0.15, -1.0, 2.0))).is_none());
        let drawn = tile_shadow(Some(shadow(0.15, 400.0, 90.0))).expect("a shadow");
        assert_eq!(f32::from(drawn.blur_radius), 24.0);
        assert_eq!(f32::from(drawn.offset.y), 8.0);
        let soft = tile_shadow(Some(shadow(0.15, 4.0, 2.0))).expect("a shadow");
        assert_eq!(f32::from(soft.blur_radius), 4.0);
        assert_eq!(f32::from(soft.offset.y), 2.0);
    }

    #[test]
    fn the_field_host_divider_inset_and_favourite_shadow_are_todays_without_a_theme() {
        let _base = ardia_theme::theme_file::base_theme_here(None);
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let seen = (quiet_field_host(), solid_space_divider(), field_text_left());
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(seen, (false, false, crate::sidebar::FIELD_TEXT_ALONE));
        for dark in [false, true] {
            let roles = ardia_theme::theme_file::base_roles(dark);
            assert!(tile_shadow(selected_tile_shadow(&roles)).is_none());
        }
    }

    #[test]
    fn themed_field_host_divider_inset_and_favourite_shadow_take_effect() {
        wearing(serde_json::json!({
            "layout": {"fieldHost": "quiet", "spaceDivider": "solid"},
            "metrics": {"fieldTextLeft": 12.5, "fieldGap": 8}
        }));
        let seen = (
            quiet_field_host(),
            solid_space_divider(),
            field_text_left(),
            crate::window::layout::field_gap(),
        );
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(seen, (true, true, 12.5, 8.0));
        let file = ardia_theme::theme_file::parse_theme_file(
            "t.json",
            r##"{"light":{"pinnedSelectedShadow":"#00000026","pinnedSelectedShadowBlur":4,"pinnedSelectedShadowY":2}}"##,
        );
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        let _themed = ardia_theme::theme_file::base_theme_here(file.roles);
        let drawn = tile_shadow(selected_tile_shadow(&ardia_theme::theme_file::base_roles(
            false,
        )))
        .expect("a shadow");
        assert_eq!(f32::from(drawn.blur_radius), 4.0);
        assert_eq!(f32::from(drawn.offset.y), 2.0);
        assert!(
            tile_shadow(selected_tile_shadow(&ardia_theme::theme_file::base_roles(
                true
            )))
            .is_none()
        );
    }

    fn wearing(doc: serde_json::Value) {
        let mut problems = Vec::new();
        let look =
            theme_look::parse_look("t.json", doc.as_object().expect("an object"), &mut problems);
        assert!(problems.is_empty(), "{problems:?}");
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::from_override(look));
    }

    #[test]
    fn the_listed_title_alone_moves_only_what_follows_it() {
        wearing(serde_json::json!({"layout": {"profileTitle": "list"}}));
        let seen = (
            field_controls_at_rest(),
            field_search_glyph(),
            selected_row_close(),
            footer_slot_follows_space_title(),
            new_tab_menu_on_hover_follows_space_title(),
            placeholder_follows_space_title(),
        );
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(seen, (false, false, false, true, true, LISTED_PLACEHOLDER));
    }

    #[test]
    fn the_dedicated_keys_turn_their_parts_on_without_the_listed_title() {
        wearing(serde_json::json!({"layout": {
            "fieldControls": "always",
            "closeButton": "selected",
            "searchGlyph": true
        }}));
        let seen = (
            field_controls_at_rest(),
            field_search_glyph(),
            selected_row_close(),
            space_title_listed(),
        );
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(seen, (true, true, true, false));
    }

    fn sizes() -> (f32, f32, f32, f32) {
        (
            crate::sidebar::field_text_size(),
            crate::sidebar::profile_dock::space_title_size(),
            crate::sidebar::profile_dock::new_button_glyph(),
            crate::sidebar::header::tools_glyph(),
        )
    }

    #[test]
    fn with_no_theme_the_sidebar_text_and_glyphs_keep_their_sizes() {
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Clear);
        let seen = sizes();
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(
            seen,
            (
                crate::primitives::tokens::type_size::body(),
                13.0,
                crate::sidebar::profile_dock::NEW_BUTTON_GLYPH,
                crate::sidebar::header::TOOLS_GLYPH
            )
        );
    }

    #[test]
    fn themed_sidebar_text_and_glyph_sizes_follow_the_theme() {
        wearing(serde_json::json!({"metrics": {
            "sidebarText": {"row": 14, "field": 12, "spaceTitle": 15},
            "headerButtons": {"glyph": 16},
            "profileDock": {"newGlyph": 17}
        }}));
        let seen = (sizes(), ardia_theme::layout::sidebar_text::row_or(13.0));
        theme_look::set_thread_look(ardia_theme::theme_look::ThreadLook::Inherit);
        assert_eq!(seen, ((12.0, 15.0, 17.0, 16.0), 14.0));
    }

    #[test]
    fn at_rest_the_field_shows_copy_and_site_controls_but_no_leading_button() {
        let secure = field_buttons_at_rest(false);
        assert!(!secure.leading && secure.page && secure.site_controls);
        let insecure = field_buttons_at_rest(true);
        assert!(insecure.leading && insecure.page && !insecure.site_controls);
    }

    #[test]
    fn only_the_selected_row_keeps_its_close_button_at_rest() {
        assert!(close_at_rest(true, false, true));
        assert!(!close_at_rest(false, false, true));
        assert!(!close_at_rest(true, true, true));
        assert!(!close_at_rest(true, false, false));
    }

    mod in_window {
        use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

        use crate::tests::support::Browser;

        struct ThreadLook;

        impl Drop for ThreadLook {
            fn drop(&mut self) {
                ardia_theme::theme_look::set_thread_look(
                    ardia_theme::theme_look::ThreadLook::Inherit,
                );
            }
        }

        fn listed_look() -> ThreadLook {
            let mut problems = Vec::new();
            let doc = serde_json::json!({"layout": {
                "profileTitle": "list",
                "fieldControls": "always",
                "closeButton": "selected",
                "searchGlyph": true
            }});
            let look = ardia_theme::theme_look::parse_look(
                "t.json",
                doc.as_object().expect("an object"),
                &mut problems,
            );
            assert!(problems.is_empty(), "{problems:?}");
            ardia_theme::theme_look::set_thread_look(
                ardia_theme::theme_look::ThreadLook::from_override(look),
            );
            ThreadLook
        }

        fn sidebar_field(cx: &mut TestAppContext) -> Browser {
            let browser = Browser::open(cx);
            browser.act(
                cx,
                ardia_state::Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new().set("addressBar", "sidebar"),
                    from_sync: false,
                },
            );
            browser.redraw(cx);
            browser
        }

        fn pointer_away(browser: &Browser, cx: &mut TestAppContext) {
            let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
            visual.simulate_mouse_move(point(px(900.), px(600.)), None, Modifiers::none());
            visual.run_until_parked();
            browser.redraw(cx);
        }

        #[gpui::test]
        fn a_listed_look_keeps_the_selected_rows_close_button_at_rest(cx: &mut TestAppContext) {
            let browser = sidebar_field(cx);
            browser.new_tab(cx, "https://a.test/");
            browser.new_tab(cx, "https://b.test/");
            browser.settle_rows(cx);
            pointer_away(&browser, cx);
            assert!(browser.bounds(cx, "row-close").is_none());
            let _look = listed_look();
            browser.redraw(cx);
            browser.settle_rows(cx);
            let active: &'static str =
                Box::leak(format!("tab-row:{}", browser.active().as_str()).into_boxed_str());
            let row = browser.bounds(cx, active).expect("the selected row");
            let close = browser
                .bounds(cx, "row-close")
                .expect("the selected row shows its close button at rest");
            assert!(row.contains(&close.center()));
        }

        #[gpui::test]
        fn a_listed_look_shows_the_field_controls_at_rest(cx: &mut TestAppContext) {
            let browser = sidebar_field(cx);
            browser.new_tab(cx, "https://a.test/");
            pointer_away(&browser, cx);
            assert!(browser.bounds(cx, "field-site-trailing").is_none());
            assert!(browser.bounds(cx, "field-site").is_none());
            let _look = listed_look();
            browser.redraw(cx);
            let field = browser.bounds(cx, "arc-address").expect("the field");
            let site = browser
                .bounds(cx, "field-site-trailing")
                .expect("site controls at rest");
            assert!(field.contains(&site.center()));
            assert!(browser.bounds(cx, "field-site").is_none());
        }
    }
}
