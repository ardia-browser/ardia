use super::*;
use serde_json::json;

fn parsed(doc: Value) -> (Option<ThemeLook>, Vec<String>) {
    let mut problems = Vec::new();
    let look = parse_look("t.json", doc.as_object().unwrap(), &mut problems);
    (look, problems)
}

#[test]
fn look_blocks_follow_the_old_rules_and_words() {
    let (look, problems) = parsed(json!({
        "type": {"family": "Avenir Next", "scale": 1.05, "sizes": {"small": 13, "huge": 9}, "weights": {"medium": "600", "bold": 650}},
        "metrics": {"rowHeight": 30, "rowGap": 20, "sidebarWidth": 240, "radius": {"row": 6, "panel": 40}},
        "layout": {"hide": ["navButtons", "toolbar"], "addressField": "bottom", "newTab": "middle"},
        "icons": {"plus": "plus.circle", "Bad": "x", "ok": "Not Ok"}
    }));
    let look = look.expect("a look");
    assert_eq!(look.family.as_deref(), Some("Avenir Next"));
    assert_eq!(look.sizes[3], 13.65);
    assert_eq!(look.sizes[4], 13.65);
    assert_eq!(look.weights[1], "600");
    assert_eq!(look.metrics.row_height, 30.0);
    assert_eq!(look.metrics.row_gap, ROW_GAP);
    assert_eq!(look.sidebar_width, Some(240.0));
    assert_eq!(look.radii["row"], 6.0);
    assert_eq!(look.hidden, vec!["navButtons".to_owned()]);
    assert!(look.address_field_bottom);
    assert_eq!(look.new_tab, None);
    assert_eq!(
        look.icons.get("plus").map(String::as_str),
        Some("plus.circle")
    );
    assert_eq!(
        problems,
        vec![
            "t.json: type.sizes.huge isn't a text size key (badge, tiny, caption, small, body, title, large)",
            "t.json: type.weights.bold must be a weight from \"100\" to \"900\" in steps of 100",
            "t.json: metrics.rowGap must be a number from 0 to 12",
            "t.json: metrics.radius.panel must be a number from 0 to 28",
            "t.json: layout.hide has \"toolbar\", which isn't a part (pinned, newTab, addressField, navButtons, sidebarButton, downloads, profile, scrollBar, commandBarFooter, emptyCard)",
            "t.json: layout.newTab must be one of top, bottom",
            "t.json: icons has \"Bad\", which isn't an SF Symbol name (lowercase letters, digits and dots)",
            "t.json: icons.ok must be an SF Symbol name (lowercase letters, digits and dots)",
        ]
    );
}

#[test]
fn the_sidebar_returns_to_the_themes_width_or_ardias_default() {
    struct Inherit;
    impl Drop for Inherit {
        fn drop(&mut self) {
            set_thread_look(ThreadLook::Inherit);
        }
    }
    let _inherit = Inherit;
    set_thread_look(ThreadLook::Clear);
    assert_eq!(home_sidebar_width(), crate::layout::DEFAULT_SIDEBAR_WIDTH);
    for (given, home) in [
        (236.0, 236.0),
        (236.4, 236.0),
        (160.0, 160.0),
        (400.0, 400.0),
    ] {
        let (look, problems) = parsed(json!({"metrics": {"sidebarWidth": given}}));
        assert!(problems.is_empty(), "{problems:?}");
        set_thread_look(ThreadLook::from_override(look));
        assert_eq!(home_sidebar_width(), home, "a theme width of {given}");
    }
    let (look, _) = parsed(json!({"metrics": {"rowHeight": 30}}));
    set_thread_look(ThreadLook::from_override(look));
    assert_eq!(home_sidebar_width(), crate::layout::DEFAULT_SIDEBAR_WIDTH);
    for out_of_range in [120.0, 520.0] {
        let (look, problems) =
            parsed(json!({"metrics": {"rowHeight": 30, "sidebarWidth": out_of_range}}));
        assert_eq!(problems.len(), 1, "{problems:?}");
        set_thread_look(ThreadLook::from_override(look));
        assert_eq!(home_sidebar_width(), crate::layout::DEFAULT_SIDEBAR_WIDTH);
    }
}

#[test]
fn no_look_blocks_means_ardias_own_look() {
    assert_eq!(parsed(json!({"dark": {}})).0, None);
    assert_eq!(parsed(json!({"type": {}})).0, None);
}

struct ActiveLookGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for ActiveLookGuard {
    fn drop(&mut self) {
        set_active_look(None);
    }
}

fn isolated_active_look() -> ActiveLookGuard {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let lock = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    set_active_look(None);
    ActiveLookGuard { _lock: lock }
}

#[test]
fn radii_keep_their_defaults_until_a_theme_sets_them() {
    let _guard = isolated_active_look();
    use crate::tokens::radius;
    assert_eq!(
        [
            radius::badge(),
            radius::control(),
            radius::card(),
            radius::sheet(),
            radius::toolbar(),
            radius::chrome(),
            radius::pinned(),
        ],
        [4.0, 8.0, 12.0, 16.0, 8.0, 10.0, 10.0]
    );
    let (look, _) = parsed(json!({"metrics": {"radius": {"panel": 20, "row": 4}}}));
    assert!(set_active_look(look));
    let themed = (radius::card(), radius::chrome(), radius::control());
    set_active_look(None);
    assert_eq!(themed, (20.0, 4.0, 8.0));
    assert_eq!(radius::card(), 12.0);
}

#[test]
fn the_default_type_scale_is_the_old_apps_and_a_theme_scales_it() {
    let _guard = isolated_active_look();
    let old = [9.0, 10.0, 11.0, 12.0, 13.0, 15.0, 17.0];
    let old_lines = [11.0, 13.0, 14.0, 15.0, 16.0, 20.0, 22.0];
    for (index, (_, size)) in TYPE_SIZES.iter().enumerate() {
        assert_eq!(size.points(), old[index], "{size:?}");
        assert_eq!(size.line_height(), old_lines[index], "{size:?}");
    }
    let (look, _) = parsed(json!({"type": {"scale": 1.2, "sizes": {"body": 14}}}));
    assert!(set_active_look(look));
    let themed = (
        TypeSize::Body.points(),
        TypeSize::Small.points(),
        TypeSize::Body.line_height(),
    );
    set_active_look(None);
    assert_eq!(themed, (16.8, 14.4, 21.0));
    assert_eq!(TypeSize::Body.points(), 13.0);
}

#[test]
fn the_page_card_radius_reads_within_its_bounds() {
    let (look, problems) = parsed(json!({"metrics": {"radius": {"pageCard": 6}}}));
    assert!(problems.is_empty(), "{problems:?}");
    let look = look.expect("a look");
    assert_eq!(look.page_card_radius, Some(6.0));
    assert_eq!(look.radii, ThemeLook::default().radii);
    for bad in [json!(25), json!(-1), json!("6"), json!(null)] {
        let (look, problems) = parsed(json!({"metrics": {"radius": {"pageCard": bad}}}));
        assert_eq!(look, None);
        assert_eq!(
            problems,
            vec!["t.json: metrics.radius.pageCard must be a number from 0 to 24"],
            "{bad}"
        );
    }
}

#[test]
fn an_unknown_radius_lists_page_card_among_the_names() {
    let (_, problems) = parsed(json!({"metrics": {"radius": {"window": 3}}}));
    assert_eq!(
        problems,
        vec![
            "t.json: metrics.radius.window isn't a radius key (row, pinned, tile, control, toolbar, panel, sheet, pageCard, floating)"
        ]
    );
}

#[test]
fn the_window_controls_x_reads_within_its_bounds() {
    let (look, problems) = parsed(json!({"metrics": {"windowControlsX": 20}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(look.expect("a look").window_controls_x, Some(20.0));
    for bad in [
        json!(13.9),
        json!(26.5),
        json!(30),
        json!("20"),
        json!(null),
    ] {
        let (look, problems) = parsed(json!({"metrics": {"windowControlsX": bad}}));
        assert_eq!(look, None);
        assert_eq!(
            problems,
            vec!["t.json: metrics.windowControlsX must be a number from 14 to 26"],
            "{bad}"
        );
    }
}

#[test]
fn page_card_radius_and_window_controls_x_are_unset_without_a_theme() {
    let (look, _) = parsed(json!({"metrics": {"rowHeight": 30}}));
    let look = look.expect("a look");
    assert_eq!(look.page_card_radius, None);
    assert_eq!(look.window_controls_x, None);
    set_thread_look(ThreadLook::Clear);
    let unthemed = (page_card_radius(), window_controls_x());
    set_thread_look(ThreadLook::Override(Box::new(look)));
    let without_them = (page_card_radius(), window_controls_x());
    set_thread_look(ThreadLook::Inherit);
    assert_eq!(unthemed, (None, None));
    assert_eq!(without_them, (None, None));
}

#[test]
fn a_thread_look_sets_the_page_card_radius_and_window_controls_x() {
    let (look, _) = parsed(json!({"metrics": {"windowControlsX": 20, "radius": {"pageCard": 6}}}));
    set_thread_look(ThreadLook::from_override(look));
    let themed = (page_card_radius(), window_controls_x());
    set_thread_look(ThreadLook::Inherit);
    assert_eq!(themed, (Some(6.0), Some(20.0)));
}

#[test]
fn the_active_look_publishes_the_page_card_radius_and_window_controls_x() {
    let _guard = isolated_active_look();
    assert_eq!((page_card_radius(), window_controls_x()), (None, None));
    let (look, _) = parsed(json!({"metrics": {"windowControlsX": 22, "radius": {"pageCard": 0}}}));
    assert!(set_active_look(look));
    let themed = (page_card_radius(), window_controls_x());
    set_active_look(None);
    assert_eq!(themed, (Some(0.0), Some(22.0)));
    assert_eq!((page_card_radius(), window_controls_x()), (None, None));
}

#[test]
fn metric_rules_sit_in_the_order_of_the_metrics() {
    for (index, rule) in METRIC_RULES.iter().enumerate() {
        assert_eq!(rule.metric as usize, index, "{}", rule.key);
        assert!(rule.min < rule.max, "{}", rule.key);
    }
    for block in METRIC_BLOCKS {
        assert!(METRIC_RULES.iter().any(|rule| rule.block == Some(block)));
    }
}

fn metric_doc(rule: &MetricRule, value: f32) -> Value {
    let leaf = json!({ rule.key: value });
    let block = match rule.block {
        Some(block) => json!({ block: leaf }),
        None => leaf,
    };
    json!({ "metrics": block })
}

fn metric_path(rule: &MetricRule) -> String {
    match rule.block {
        Some(block) => format!("metrics.{block}.{}", rule.key),
        None => format!("metrics.{}", rule.key),
    }
}

#[test]
fn every_metric_takes_its_bounds_and_refuses_past_them() {
    for rule in &METRIC_RULES {
        for edge in [rule.min, rule.max] {
            let (look, problems) = parsed(metric_doc(rule, edge));
            assert!(problems.is_empty(), "{problems:?}");
            let look = look.expect("a look");
            assert_eq!(look.tuned[rule.metric as usize], Some(edge), "{}", rule.key);
        }
        for past in [rule.min - 1.0, rule.max + 1.0] {
            let (look, problems) = parsed(metric_doc(rule, past));
            assert!(look.is_none(), "{}", rule.key);
            assert_eq!(
                problems,
                vec![format!(
                    "t.json: {} must be a number from {} to {}",
                    metric_path(rule),
                    rule.min,
                    rule.max
                )]
            );
        }
    }
}

#[test]
fn metric_blocks_name_unknown_keys_and_refuse_non_objects() {
    let (look, problems) = parsed(json!({"metrics": {
        "commandBar": {"width": 600, "wide": 1},
        "peek": 3,
        "radius": {"floating": 12}
    }}));
    let look = look.expect("a look");
    assert_eq!(look.tuned[Metric::CommandBarWidth as usize], Some(600.0));
    assert_eq!(look.tuned[Metric::FloatingRadius as usize], Some(12.0));
    assert_eq!(
        problems,
        vec![
            "t.json: metrics.commandBar.wide isn't a commandBar key (width, inputHeight, rowHeight, rowGap, rowRadius, radius, rowInset, top, inputText, rowText, iconLeft, textLeft, iconSize, dividerInset, iconTile, iconTileRadius, rowWeight, maxRows)".to_owned(),
            "t.json: metrics.peek must be an object".to_owned(),
        ]
    );
}

#[test]
fn the_command_bar_footer_can_be_hidden_and_shows_by_default() {
    set_thread_look(ThreadLook::Clear);
    assert!(!hides("commandBarFooter"));
    let (look, problems) = parsed(json!({"layout": {"hide": ["commandBarFooter"]}}));
    assert!(problems.is_empty(), "{problems:?}");
    set_thread_look(ThreadLook::from_override(look));
    assert!(hides("commandBarFooter"));
    assert!(layout_options().scroll_bar == ScrollBar::Shown);
    set_thread_look(ThreadLook::Inherit);
}

#[test]
fn an_empty_space_keeps_its_card_unless_the_theme_hides_it() {
    set_thread_look(ThreadLook::Clear);
    assert!(!hides("emptyCard"));
    let (look, problems) = parsed(json!({"layout": {"hide": ["emptyCard"]}}));
    assert!(problems.is_empty(), "{problems:?}");
    set_thread_look(ThreadLook::from_override(look));
    assert!(hides("emptyCard"));
    assert!(!hides("commandBarFooter"));
    assert!(layout_options().scroll_bar == ScrollBar::Shown);
    set_thread_look(ThreadLook::Inherit);
}

#[test]
fn the_empty_card_part_is_matched_exactly() {
    for wrong in ["EmptyCard", "emptycard", "emptyCard ", "empty"] {
        let (look, problems) = parsed(json!({"layout": {"hide": [wrong]}}));
        assert_eq!(problems.len(), 1, "{wrong}: {problems:?}");
        assert!(problems[0].contains("isn't a part"), "{problems:?}");
        set_thread_look(ThreadLook::from_override(look));
        assert!(!hides("emptyCard"), "{wrong}");
    }
    set_thread_look(ThreadLook::Inherit);
}

#[test]
fn layout_options_parse_and_name_bad_values() {
    let (look, problems) = parsed(json!({"layout": {
        "profileSwitcher": "icons",
        "footerNewButton": true,
        "profileTitle": "list",
        "hide": ["scrollBar"]
    }}));
    let look = look.expect("a look");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.layout,
        LayoutOptions {
            profile_switcher: ProfileSwitcher::Icons,
            footer_new_button: true,
            profile_title: ProfileTitle::List,
            scroll_bar: ScrollBar::Hidden,
            ..LayoutOptions::default()
        }
    );
    assert_eq!(look.hidden, vec!["scrollBar".to_owned()]);
    let (look, problems) = parsed(json!({"layout": {
        "profileSwitcher": "automatic",
        "footerNewButton": "yes",
        "profileTitle": 1
    }}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec![
            "t.json: layout.profileSwitcher must be one of dots, icons".to_owned(),
            "t.json: layout.footerNewButton must be true or false".to_owned(),
            "t.json: layout.profileTitle must be one of header, list".to_owned(),
        ]
    );
}

#[test]
fn the_listed_sidebar_keys_parse_on_their_own_and_default_to_today() {
    let (look, problems) = parsed(json!({"layout": {
        "fieldControls": "always",
        "closeButton": "selected",
        "searchGlyph": true
    }}));
    assert!(problems.is_empty(), "{problems:?}");
    let look = look.expect("a look");
    assert_eq!(
        look.layout,
        LayoutOptions {
            field_controls: FieldControls::Always,
            tab_close_button: TabCloseButton::Selected,
            search_glyph: true,
            ..LayoutOptions::default()
        }
    );
    assert_eq!(look.layout.profile_title, ProfileTitle::Header);
    let (look, problems) = parsed(json!({"layout": {
        "fieldControls": "hover",
        "closeButton": "hover",
        "searchGlyph": false,
        "profileTitle": "list"
    }}));
    assert!(problems.is_empty(), "{problems:?}");
    let layout = look.expect("a look").layout;
    assert!(layout.field_controls == FieldControls::Hover);
    assert!(layout.tab_close_button == TabCloseButton::Hover);
    assert!(!layout.search_glyph);
    let defaults = LayoutOptions::default();
    assert!(defaults.field_controls == FieldControls::Hover);
    assert!(defaults.tab_close_button == TabCloseButton::Hover);
    assert!(!defaults.search_glyph);
}

#[test]
fn the_nav_glyph_key_picks_arrows_and_defaults_to_chevrons() {
    assert!(LayoutOptions::default().nav_glyph == NavGlyph::Chevron);
    let (look, problems) = parsed(json!({"layout": {"navGlyph": "arrow"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.expect("a look").layout,
        LayoutOptions {
            nav_glyph: NavGlyph::Arrow,
            ..LayoutOptions::default()
        }
    );
    let (look, problems) = parsed(json!({"layout": {"navGlyph": "chevron"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.nav_glyph == NavGlyph::Chevron));
    let (look, problems) = parsed(json!({"layout": {"navGlyph": "triangle"}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec!["t.json: layout.navGlyph must be one of chevron, arrow".to_owned()]
    );
}

#[test]
fn the_header_trailing_metric_parses_within_bounds() {
    let (look, problems) = parsed(json!({"metrics": {"headerButtons": {"trailing": 22}}}));
    assert!(problems.is_empty(), "{problems:?}");
    let look = look.expect("a look");
    assert_eq!(
        look.tuned[Metric::HeaderButtonTrailing as usize],
        Some(22.0)
    );
    let (_, problems) = parsed(json!({"metrics": {"headerButtons": {"trailing": 80}}}));
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn the_listed_sidebar_keys_name_bad_values() {
    let (look, problems) = parsed(json!({"layout": {
        "fieldControls": true,
        "closeButton": "always",
        "searchGlyph": "yes"
    }}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec![
            "t.json: layout.fieldControls must be one of hover, always".to_owned(),
            "t.json: layout.closeButton must be one of hover, selected".to_owned(),
            "t.json: layout.searchGlyph must be true or false".to_owned(),
        ]
    );
}

#[test]
fn hover_card_and_switcher_metrics_parse_within_bounds() {
    let (look, problems) = parsed(json!({"metrics": {
        "hoverCard": {"delay": 0.2},
        "tabSwitcher": {"card": 160, "cardHeight": 126, "radius": 10, "gap": 8}
    }}));
    assert!(problems.is_empty(), "{problems:?}");
    set_thread_look(ThreadLook::from_override(look));
    let tuned = [
        metric(Metric::HoverCardDelay),
        metric(Metric::SwitcherCard),
        metric(Metric::SwitcherCardHeight),
        metric(Metric::SwitcherCardRadius),
        metric(Metric::SwitcherGap),
    ];
    set_thread_look(ThreadLook::Inherit);
    assert_eq!(
        tuned,
        [Some(0.2), Some(160.0), Some(126.0), Some(10.0), Some(8.0)]
    );
    let (look, problems) = parsed(json!({"metrics": {
        "hoverCard": {"delay": 2.5},
        "tabSwitcher": {"card": 99, "cardHeight": 201, "radius": -1, "gap": 25, "wide": 1}
    }}));
    assert!(look.is_none());
    assert_eq!(problems.len(), 6, "{problems:?}");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.hoverCard.delay"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.tabSwitcher.card "))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("wide isn't a tabSwitcher key (card, cardHeight, radius, gap)"))
    );
}

#[test]
fn sidebar_text_and_glyph_metrics_parse_within_bounds() {
    set_thread_look(ThreadLook::Clear);
    let unset = [
        metric(Metric::SidebarRowText),
        metric(Metric::SidebarFieldText),
        metric(Metric::SidebarSpaceTitleText),
        metric(Metric::HeaderButtonGlyph),
        metric(Metric::ProfileDockNewGlyph),
        metric(Metric::ProfileDockEmoji),
    ];
    assert_eq!(unset, [None; 6]);
    let (look, problems) = parsed(json!({"metrics": {
        "sidebarText": {"row": 14, "field": 13, "spaceTitle": 13},
        "headerButtons": {"glyph": 16},
        "profileDock": {"newGlyph": 17, "emoji": 12}
    }}));
    assert!(problems.is_empty(), "{problems:?}");
    set_thread_look(ThreadLook::from_override(look));
    let tuned = [
        metric(Metric::SidebarRowText),
        metric(Metric::SidebarFieldText),
        metric(Metric::SidebarSpaceTitleText),
        metric(Metric::HeaderButtonGlyph),
        metric(Metric::ProfileDockNewGlyph),
        metric(Metric::ProfileDockEmoji),
    ];
    set_thread_look(ThreadLook::Inherit);
    assert_eq!(
        tuned,
        [
            Some(14.0),
            Some(13.0),
            Some(13.0),
            Some(16.0),
            Some(17.0),
            Some(12.0)
        ]
    );
    let (look, problems) = parsed(json!({"metrics": {
        "sidebarText": {"row": 10.5, "field": 18.5, "spaceTitle": "13", "tab": 13},
        "headerButtons": {"glyph": 21},
        "profileDock": {"newGlyph": 9, "emoji": 30}
    }}));
    assert!(look.is_none());
    assert_eq!(problems.len(), 7, "{problems:?}");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.sidebarText.row "))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.sidebarText.spaceTitle "))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.headerButtons.glyph "))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("metrics.profileDock.newGlyph "))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("tab isn't a sidebarText key (row, field, spaceTitle)"))
    );
}

#[test]
fn the_pinned_rows_key_balances_rows_and_defaults_to_fill() {
    assert!(LayoutOptions::default().pinned_rows == PinnedRows::Fill);
    let (look, problems) = parsed(json!({"layout": {"pinnedRows": "balanced"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.expect("a look").layout,
        LayoutOptions {
            pinned_rows: PinnedRows::Balanced,
            ..LayoutOptions::default()
        }
    );
    let (look, problems) = parsed(json!({"layout": {"pinnedRows": "fill"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.pinned_rows == PinnedRows::Fill));
    let (look, problems) = parsed(json!({"layout": {"pinnedRows": true}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec!["t.json: layout.pinnedRows must be one of fill, balanced".to_owned()]
    );
}

#[test]
fn the_command_bar_layout_keys_move_the_hint_and_label_and_default_to_today() {
    let defaults = LayoutOptions::default();
    assert!(defaults.command_bar_hint == CommandBarHint::Row);
    assert!(defaults.open_tab_label == OpenTabLabel::Action);
    let (look, problems) =
        parsed(json!({"layout": {"commandBarHint": "field", "openTabLabel": "host"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.expect("a look").layout,
        LayoutOptions {
            command_bar_hint: CommandBarHint::Field,
            open_tab_label: OpenTabLabel::Host,
            ..LayoutOptions::default()
        }
    );
    let (look, problems) =
        parsed(json!({"layout": {"commandBarHint": "row", "openTabLabel": "action"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout == LayoutOptions::default()));
    let (look, problems) = parsed(json!({"layout": {"commandBarHint": 1, "openTabLabel": "url"}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec![
            "t.json: layout.commandBarHint must be one of row, field".to_owned(),
            "t.json: layout.openTabLabel must be one of action, host".to_owned(),
        ]
    );
}

#[test]
fn the_pointer_cursor_key_turns_the_hand_off_and_defaults_to_today() {
    assert!(LayoutOptions::default().cursor == ControlCursor::Pointer);
    let (look, problems) = parsed(json!({"layout": {"pointerCursor": false}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.expect("a look").layout,
        LayoutOptions {
            cursor: ControlCursor::Arrow,
            ..LayoutOptions::default()
        }
    );
    let (look, problems) = parsed(json!({"layout": {"pointerCursor": true}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.cursor == ControlCursor::Pointer));
    let (look, problems) = parsed(json!({"layout": {"pointerCursor": "no"}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec!["t.json: layout.pointerCursor must be true or false".to_owned()]
    );
}

#[test]
fn the_field_host_and_space_divider_keys_default_to_today() {
    let defaults = LayoutOptions::default();
    assert!(defaults.field_host == FieldHost::Strong);
    assert!(defaults.space_divider == SpaceDivider::Dashed);
    let (look, problems) =
        parsed(json!({"layout": {"fieldHost": "quiet", "spaceDivider": "solid"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        look.expect("a look").layout,
        LayoutOptions {
            field_host: FieldHost::Quiet,
            space_divider: SpaceDivider::Solid,
            ..LayoutOptions::default()
        }
    );
    let (look, problems) =
        parsed(json!({"layout": {"fieldHost": "strong", "spaceDivider": "dashed"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout == LayoutOptions::default()));
    let (look, problems) = parsed(json!({"layout": {"fieldHost": "bold", "spaceDivider": 1}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec![
            "t.json: layout.fieldHost must be one of strong, quiet".to_owned(),
            "t.json: layout.spaceDivider must be one of dashed, solid".to_owned(),
        ]
    );
}

#[test]
fn the_dark_chrome_key_defaults_to_dark() {
    assert!(LayoutOptions::default().dark_chrome == DarkChrome::Dark);
    let (look, problems) = parsed(json!({"layout": {"darkChrome": "tinted"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.dark_chrome == DarkChrome::Tinted);
    let (look, problems) = parsed(json!({"layout": {"darkChrome": "dark"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.dark_chrome == DarkChrome::Dark));
    let (look, problems) = parsed(json!({"layout": {"darkChrome": true}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec!["t.json: layout.darkChrome must be one of dark, tinted".to_owned()]
    );
}

#[test]
fn the_space_icon_key_defaults_to_muted() {
    assert!(LayoutOptions::default().space_icon == SpaceIcon::Muted);
    let (look, problems) = parsed(json!({"layout": {"spaceIcon": "vivid"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.space_icon == SpaceIcon::Vivid);
    let (look, problems) = parsed(json!({"layout": {"spaceIcon": "muted"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.space_icon == SpaceIcon::Muted));
    let (look, problems) = parsed(json!({"layout": {"spaceIcon": "loud"}}));
    assert!(look.is_none());
    assert_eq!(
        problems,
        vec!["t.json: layout.spaceIcon must be one of muted, vivid".to_owned()]
    );
}

#[test]
fn space_defaults_parse_within_bounds_and_set_where_a_new_look_starts() {
    let swatch = crate::RgbaColor::hex(0xF29BBB);
    set_thread_look(ThreadLook::Clear);
    let today = crate::ProfileTheme::starting(swatch);
    assert_eq!(
        today.look.intensity,
        crate::profile_theme::STARTING_INTENSITY
    );
    assert_eq!(today.look.grain, 0.0);
    let (look, problems) = parsed(json!({"spaceDefaults": {"intensity": 0.8, "grain": 0}}));
    assert!(problems.is_empty(), "{problems:?}");
    let look = look.expect("a look");
    assert_eq!(
        look.space_defaults,
        Some(SpaceDefaults {
            intensity: Some(0.8),
            grain: Some(0.0)
        })
    );
    set_thread_look(ThreadLook::Override(Box::new(look)));
    let started = crate::ProfileTheme::starting(swatch);
    assert_eq!(started.look.intensity, 0.8);
    assert_eq!(started.look.grain, 0.0);
    let picked = crate::ProfileTheme::solid(swatch, None, None);
    assert_eq!(picked.look.intensity, 0.8);
    assert_eq!(
        crate::ProfileTheme::solid(swatch, Some(0.83), Some(1.0))
            .look
            .intensity,
        0.83
    );
    let (look, _) = parsed(json!({"spaceDefaults": {"grain": 0.5}}));
    set_thread_look(ThreadLook::from_override(look));
    let grainy = crate::ProfileTheme::starting(swatch);
    assert_eq!(
        grainy.look.intensity,
        crate::profile_theme::STARTING_INTENSITY
    );
    assert_eq!(grainy.look.grain, 0.5);
    set_thread_look(ThreadLook::Inherit);
    let (look, mut problems) =
        parsed(json!({"spaceDefaults": {"intensity": 2, "grain": "x", "noise": 1}}));
    assert!(look.is_none_or(|look| look.space_defaults.is_none()));
    problems.sort();
    assert_eq!(
        problems,
        vec![
            "t.json: spaceDefaults has an unknown key noise".to_owned(),
            "t.json: spaceDefaults.grain must be a number from 0 to 1".to_owned(),
            "t.json: spaceDefaults.intensity must be a number from 0 to 1".to_owned(),
        ]
    );
    let (_, problems) = parsed(json!({"spaceDefaults": 0.8}));
    assert_eq!(
        problems,
        vec!["t.json: spaceDefaults must be an object with intensity and grain".to_owned()]
    );
}

#[test]
fn the_space_tint_stays_stock_until_a_theme_asks_for_full() {
    assert!(LayoutOptions::default().space_tint == SpaceTint::Stock);
    let (look, problems) = parsed(json!({"layout": {"spaceTint": "full"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.space_tint == SpaceTint::Full);
    let (look, problems) = parsed(json!({"layout": {"spaceTint": "solid"}}));
    assert!(look.is_none_or(|look| look.layout.space_tint == SpaceTint::Stock));
    assert_eq!(
        problems,
        vec!["t.json: layout.spaceTint must be one of stock, full".to_owned()]
    );
}

#[test]
fn the_window_material_stays_hud_until_a_theme_asks_for_vibrant() {
    assert!(LayoutOptions::default().window_material == WindowMaterial::Hud);
    let (look, problems) = parsed(json!({"layout": {"windowMaterial": "vibrant"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.window_material == WindowMaterial::Vibrant);
    let (look, problems) = parsed(json!({"layout": {"windowMaterial": "glass"}}));
    assert!(look.is_none_or(|look| look.layout.window_material == WindowMaterial::Hud));
    assert_eq!(
        problems,
        vec!["t.json: layout.windowMaterial must be one of hud, vibrant".to_owned()]
    );
}

#[test]
fn the_space_palette_key_defaults_to_stock() {
    assert!(LayoutOptions::default().space_palette == PaletteSource::Stock);
    let (look, problems) = parsed(json!({"layout": {"spacePalette": "derived"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.space_palette == PaletteSource::Derived);
    let (_, problems) = parsed(json!({"layout": {"spacePalette": 1}}));
    assert_eq!(
        problems,
        vec!["t.json: layout.spacePalette must be one of stock, derived".to_owned()]
    );
}

#[test]
fn the_migration_banner_is_off_unless_a_theme_brings_its_own_words() {
    assert!(!LayoutOptions::default().migration_banner);
    let (look, problems) = parsed(json!({"layout": {"migrationBanner": {
        "until": "2026-12-22",
        "title": "{days} days left",
        "titleOneDay": "1 day left",
        "button": "Import",
        "colors": {"fill": "#112233"}
    }}}));
    assert!(problems.is_empty(), "{problems:?}");
    let look = look.expect("a look");
    assert!(look.layout.migration_banner);
    let banner = look.migration_banner.expect("a banner");
    assert_eq!(
        banner.until,
        Some(MigrationDeadline {
            year: 2026,
            month: 12,
            day: 22
        })
    );
    assert_eq!(banner.title, "{days} days left");
    assert_eq!(banner.title_one_day.as_deref(), Some("1 day left"));
    assert_eq!(banner.detail, None);
    assert_eq!(banner.colors.fill, RgbaColor::hex(0x112233));
    assert_eq!(banner.colors.text, BannerColors::default().text);
    let (look, problems) = parsed(json!({"layout": {"migrationBanner": false}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(look, None);
    for (bad, problem) in [
        (json!(true), "must be false or an object"),
        (json!("2026-12-22"), "must be false or an object"),
        (json!({}), ".title is required"),
        (json!({"title": ""}), ".title must be 1 to 120 characters"),
        (
            json!({"title": "x", "until": "2026-02-30"}),
            ".until must be a YYYY-MM-DD date",
        ),
        (
            json!({"title": "x", "colors": {"fill": "red-ish"}}),
            ".colors.fill must be a color",
        ),
        (
            json!({"title": "x", "url": "https://example.com"}),
            ".url is not one of until, title, titleOneDay, detail, unit, unitOneDay, button, colors",
        ),
    ] {
        let (_, problems) = parsed(json!({"layout": {"migrationBanner": bad}}));
        let separator = if problem.starts_with('.') { "" } else { " " };
        assert_eq!(
            problems,
            vec![format!(
                "t.json: layout.migrationBanner{separator}{problem}"
            )]
        );
    }
}

#[test]
fn the_toolbar_swipes_spaces_only_when_a_theme_asks() {
    assert!(LayoutOptions::default().toolbar_swipe == ToolbarSwipe::Off);
    let (look, problems) = parsed(json!({"layout": {"toolbarSwipe": "none"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.toolbar_swipe == ToolbarSwipe::Off));
    let (look, problems) = parsed(json!({"layout": {"toolbarSwipe": "spaces"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.toolbar_swipe == ToolbarSwipe::Spaces);
    let (_, problems) = parsed(json!({"layout": {"toolbarSwipe": true}}));
    assert_eq!(
        problems,
        vec!["t.json: layout.toolbarSwipe must be one of none, spaces".to_owned()]
    );
}

#[test]
fn the_tab_tooltip_key_defaults_to_the_address() {
    assert!(LayoutOptions::default().tab_tooltip == TabTooltip::Address);
    let (look, problems) = parsed(json!({"layout": {"tabTooltip": "address"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.is_none_or(|look| look.layout.tab_tooltip == TabTooltip::Address));
    let (look, problems) = parsed(json!({"layout": {"tabTooltip": "rename"}}));
    assert!(problems.is_empty(), "{problems:?}");
    assert!(look.expect("a look").layout.tab_tooltip == TabTooltip::Rename);
    let (_, problems) = parsed(json!({"layout": {"tabTooltip": true}}));
    assert_eq!(
        problems,
        vec!["t.json: layout.tabTooltip must be one of address, rename".to_owned()]
    );
}

#[test]
fn space_presets_parse_and_stay_bounded() {
    assert!(ThemeLook::default().space_presets.is_empty());
    let (look, problems) = parsed(json!({"spacePresets": [
        {"name": "Pink", "color": "#F29BBB", "intensity": 0.83, "grain": 0},
        {"name": "Purple", "color": "A6729D"}
    ]}));
    assert!(problems.is_empty(), "{problems:?}");
    let presets = look.expect("a look").space_presets;
    assert_eq!(presets.len(), 2);
    assert_eq!(presets[0].name, "Pink");
    assert_eq!(presets[0].color.to_hex_rgb(), "#F29BBB");
    assert_eq!(
        (presets[0].intensity, presets[0].grain),
        (Some(0.83), Some(0.0))
    );
    assert_eq!((presets[1].intensity, presets[1].grain), (None, None));
    let many: Vec<Value> = (0..30)
        .map(|i| json!({"name": format!("c{i}"), "color": "#123456"}))
        .collect();
    let (look, problems) = parsed(json!({ "spacePresets": many }));
    assert_eq!(look.expect("a look").space_presets.len(), MAX_SPACE_PRESETS);
    assert_eq!(
        problems,
        vec!["t.json: spacePresets has 30 entries; the first 24 are used".to_owned()]
    );
    let (look, problems) = parsed(json!({"spacePresets": [
        {"name": "", "color": "#123456"},
        {"name": "x".repeat(25), "color": "#123456"},
        {"name": "Bad", "color": "pink"},
        {"name": "Odd", "color": "#123456", "intensity": 2, "extra": 1},
        "nope"
    ]}));
    let presets = look.map(|l| l.space_presets).unwrap_or_default();
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].intensity, None);
    assert_eq!(
        problems,
        vec![
            "t.json: spacePresets[0].name must be 1 to 24 characters".to_owned(),
            "t.json: spacePresets[1].name must be 1 to 24 characters".to_owned(),
            "t.json: spacePresets[2].color must be a #RRGGBB colour".to_owned(),
            "t.json: spacePresets[3] has an unknown key extra".to_owned(),
            "t.json: spacePresets[3].intensity must be a number from 0 to 1".to_owned(),
            "t.json: spacePresets[4] must be an object with name and color".to_owned(),
        ]
    );
    let (_, problems) = parsed(json!({"spacePresets": {"name": "x"}}));
    assert_eq!(
        problems,
        vec!["t.json: spacePresets must be a list of {name, color} objects".to_owned()]
    );
}

#[test]
fn without_a_look_no_metric_is_tuned_and_layout_options_are_default() {
    set_thread_look(ThreadLook::Clear);
    let unset: Vec<Option<f32>> = METRIC_RULES.iter().map(|r| metric(r.metric)).collect();
    let options = layout_options();
    set_thread_look(ThreadLook::Inherit);
    assert!(unset.iter().all(Option::is_none));
    assert_eq!(options, LayoutOptions::default());
}

#[test]
fn a_thread_look_tunes_metrics_and_layout_options() {
    let (look, _) = parsed(json!({
        "metrics": {"sidebarInset": 12, "profileDock": {"glyph": 14}},
        "layout": {"profileSwitcher": "dots"}
    }));
    set_thread_look(ThreadLook::from_override(look));
    let got = (
        metric(Metric::SidebarInset),
        metric(Metric::ProfileDockGlyph),
        metric(Metric::RowFavicon),
        layout_options().profile_switcher,
    );
    set_thread_look(ThreadLook::Inherit);
    assert_eq!(got, (Some(12.0), Some(14.0), None, ProfileSwitcher::Dots));
}

#[test]
fn the_active_look_publishes_metrics_and_layout_options() {
    let _guard = isolated_active_look();
    let (look, _) = parsed(json!({
        "metrics": {"commandBar": {"top": 0.25}},
        "layout": {"profileTitle": "list"}
    }));
    assert!(set_active_look(look));
    let themed = (
        metric(Metric::CommandBarTop),
        layout_options().profile_title,
    );
    set_active_look(None);
    assert_eq!(themed, (Some(0.25), ProfileTitle::List));
    assert_eq!(metric(Metric::CommandBarTop), None);
    assert_eq!(layout_options(), LayoutOptions::default());
}
