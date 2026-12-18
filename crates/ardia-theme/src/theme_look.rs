use std::collections::BTreeMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Map, Value};

use crate::color::RgbaColor;
use crate::tokens::TypeSize;

pub const LOOK_KEYS: [&str; 6] = [
    "type",
    "metrics",
    "layout",
    "icons",
    "spacePresets",
    "spaceDefaults",
];
pub const MAX_SPACE_PRESETS: usize = 24;
pub const SPACE_PRESET_NAME: std::ops::RangeInclusive<usize> = 1..=24;
pub const MONO_FAMILY: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};
pub const TYPE_SIZES: [(&str, TypeSize); 7] = [
    ("badge", TypeSize::Badge),
    ("tiny", TypeSize::Tiny),
    ("caption", TypeSize::Caption),
    ("small", TypeSize::Small),
    ("body", TypeSize::Body),
    ("title", TypeSize::Title),
    ("large", TypeSize::Large),
];
const WEIGHTS: [(&str, &str); 4] = [
    ("regular", "400"),
    ("medium", "500"),
    ("semibold", "600"),
    ("bold", "700"),
];
const FONT_WEIGHTS: [&str; 9] = [
    "100", "200", "300", "400", "500", "600", "700", "800", "900",
];
const RADII: [(&str, f32, f32); 7] = [
    ("row", crate::layout::sidebar::ROW_RADIUS, 24.0),
    ("pinned", crate::layout::sidebar::PINNED_TILE_RADIUS, 24.0),
    ("tile", crate::tokens::radius::CONTROL, 24.0),
    ("control", crate::tokens::radius::BADGE, 12.0),
    ("toolbar", crate::tokens::radius::TOOLBAR, 24.0),
    ("panel", crate::tokens::radius::CARD, 28.0),
    ("sheet", crate::tokens::radius::SHEET, 32.0),
];
pub const CHROME_PARTS: [&str; 10] = [
    "pinned",
    "newTab",
    "addressField",
    "navButtons",
    "sidebarButton",
    "downloads",
    "profile",
    "scrollBar",
    "commandBarFooter",
    "emptyCard",
];
const PAGE_CARD: &str = "pageCard";
const PLACES: [&str; 2] = ["top", "bottom"];
pub const PAGE_CARD_RADIUS_MAX: f32 = 24.0;
pub const WINDOW_CONTROLS_X_RANGE: (f32, f32) = (14.0, 26.0);
pub const ROW_HEIGHT: f32 = 34.0;
pub const ROW_GAP: f32 = 3.0;
pub const PINNED_HEIGHT: f32 = 41.0;
pub const PROFILE_DOCK_SHOWN: &str = "profile_dock_shown";
const FLOATING: &str = "floating";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    SidebarInset,
    RowFavicon,
    RowTitleGap,
    FieldHeight,
    PinnedGap,
    PinnedFavicon,
    CommandBarWidth,
    CommandBarInputHeight,
    CommandBarRowHeight,
    CommandBarRowGap,
    CommandBarRowRadius,
    CommandBarRadius,
    CommandBarRowInset,
    CommandBarTop,
    CommandBarInputText,
    CommandBarRowText,
    HeaderButtonSize,
    HeaderButtonPitch,
    HeaderToggleX,
    ProfileDockWidth,
    ProfileDockHeight,
    ProfileDockPitch,
    ProfileDockGlyph,
    PeekInset,
    FloatingRadius,
    PeekInsetX,
    PeekInsetY,
    PeekRadius,
    PeekShadowOpacity,
    PeekShadowBlur,
    PeekShadowY,
    PeekOpenResponse,
    PeekOpenDamping,
    PeekCloseResponse,
    PeekCloseDamping,
    SplitDividerHit,
    SplitHandleFade,
    CommandBarIconLeft,
    CommandBarTextLeft,
    CommandBarIconSize,
    TooltipDelay,
    TooltipFade,
    TooltipText,
    TooltipMaxWidth,
    TooltipRadius,
    TooltipPadding,
    TooltipPaddingY,
    TooltipPointerRadius,
    FindBarHeight,
    FindBarRadius,
    SmallWindowWidth,
    SmallWindowHeight,
    SmallWindowMinWidth,
    SmallWindowMinHeight,
    HoverCardDelay,
    SwitcherCard,
    SwitcherCardHeight,
    SwitcherCardRadius,
    SwitcherGap,
    SidebarRowText,
    SidebarFieldText,
    SidebarSpaceTitleText,
    HeaderButtonGlyph,
    ProfileDockNewGlyph,
    HeaderButtonTrailing,
    PinnedMinWidth,
    CommandBarDividerInset,
    CommandBarIconTile,
    CommandBarIconTileRadius,
    CommandBarRowWeight,
    CommandBarMaxRows,
    FieldTextLeft,
    FieldGap,
    NewTabGlyph,
    NewTabStroke,
    ProfileDockEmoji,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetricRule {
    pub metric: Metric,
    pub block: Option<&'static str>,
    pub key: &'static str,
    pub min: f32,
    pub max: f32,
}

const fn rule(
    metric: Metric,
    block: Option<&'static str>,
    key: &'static str,
    min: f32,
    max: f32,
) -> MetricRule {
    MetricRule {
        metric,
        block,
        key,
        min,
        max,
    }
}

const COMMAND_BAR: Option<&str> = Some("commandBar");
const HEADER_BUTTONS: Option<&str> = Some("headerButtons");
const PROFILE_DOCK: Option<&str> = Some("profileDock");
const PEEK: Option<&str> = Some("peek");
const SPLIT_VIEW: Option<&str> = Some("splitView");
const RADIUS: Option<&str> = Some("radius");
const TOOLTIP: Option<&str> = Some("tooltip");
const FIND_BAR: Option<&str> = Some("findBar");
const SMALL_WINDOW: Option<&str> = Some("smallWindow");
const HOVER_CARD: Option<&str> = Some("hoverCard");
const TAB_SWITCHER: Option<&str> = Some("tabSwitcher");
const SIDEBAR_TEXT: Option<&str> = Some("sidebarText");
pub const METRIC_COUNT: usize = 76;
pub const METRIC_RULES: [MetricRule; METRIC_COUNT] = [
    rule(Metric::SidebarInset, None, "sidebarInset", 4.0, 16.0),
    rule(Metric::RowFavicon, None, "rowFavicon", 12.0, 24.0),
    rule(Metric::RowTitleGap, None, "rowTitleGap", 4.0, 16.0),
    rule(Metric::FieldHeight, None, "fieldHeight", 28.0, 48.0),
    rule(Metric::PinnedGap, None, "pinnedGap", 2.0, 16.0),
    rule(Metric::PinnedFavicon, None, "pinnedFavicon", 12.0, 24.0),
    rule(Metric::CommandBarWidth, COMMAND_BAR, "width", 480.0, 900.0),
    rule(
        Metric::CommandBarInputHeight,
        COMMAND_BAR,
        "inputHeight",
        44.0,
        80.0,
    ),
    rule(
        Metric::CommandBarRowHeight,
        COMMAND_BAR,
        "rowHeight",
        28.0,
        64.0,
    ),
    rule(Metric::CommandBarRowGap, COMMAND_BAR, "rowGap", 0.0, 8.0),
    rule(
        Metric::CommandBarRowRadius,
        COMMAND_BAR,
        "rowRadius",
        0.0,
        16.0,
    ),
    rule(Metric::CommandBarRadius, COMMAND_BAR, "radius", 0.0, 28.0),
    rule(
        Metric::CommandBarRowInset,
        COMMAND_BAR,
        "rowInset",
        0.0,
        16.0,
    ),
    rule(Metric::CommandBarTop, COMMAND_BAR, "top", 0.1, 0.5),
    rule(
        Metric::CommandBarInputText,
        COMMAND_BAR,
        "inputText",
        13.0,
        24.0,
    ),
    rule(
        Metric::CommandBarRowText,
        COMMAND_BAR,
        "rowText",
        11.0,
        18.0,
    ),
    rule(Metric::HeaderButtonSize, HEADER_BUTTONS, "size", 24.0, 36.0),
    rule(
        Metric::HeaderButtonPitch,
        HEADER_BUTTONS,
        "pitch",
        28.0,
        40.0,
    ),
    rule(
        Metric::HeaderToggleX,
        HEADER_BUTTONS,
        "toggleX",
        60.0,
        120.0,
    ),
    rule(Metric::ProfileDockWidth, PROFILE_DOCK, "width", 24.0, 48.0),
    rule(
        Metric::ProfileDockHeight,
        PROFILE_DOCK,
        "height",
        24.0,
        40.0,
    ),
    rule(Metric::ProfileDockPitch, PROFILE_DOCK, "pitch", 24.0, 48.0),
    rule(Metric::ProfileDockGlyph, PROFILE_DOCK, "glyph", 10.0, 18.0),
    rule(Metric::PeekInset, PEEK, "inset", 0.02, 0.2),
    rule(Metric::FloatingRadius, RADIUS, FLOATING, 0.0, 28.0),
    rule(Metric::PeekInsetX, PEEK, "insetX", 0.0, 240.0),
    rule(Metric::PeekInsetY, PEEK, "insetY", 0.0, 48.0),
    rule(Metric::PeekRadius, PEEK, "radius", 0.0, 28.0),
    rule(Metric::PeekShadowOpacity, PEEK, "shadowOpacity", 0.0, 1.0),
    rule(Metric::PeekShadowBlur, PEEK, "shadowBlur", 0.0, 40.0),
    rule(Metric::PeekShadowY, PEEK, "shadowY", 0.0, 24.0),
    rule(Metric::PeekOpenResponse, PEEK, "openResponse", 0.08, 0.6),
    rule(Metric::PeekOpenDamping, PEEK, "openDamping", 0.8, 1.0),
    rule(Metric::PeekCloseResponse, PEEK, "closeResponse", 0.08, 0.6),
    rule(Metric::PeekCloseDamping, PEEK, "closeDamping", 0.8, 1.0),
    rule(Metric::SplitDividerHit, SPLIT_VIEW, "dividerHit", 4.0, 32.0),
    rule(Metric::SplitHandleFade, SPLIT_VIEW, "handleFade", 0.0, 0.4),
    rule(
        Metric::CommandBarIconLeft,
        COMMAND_BAR,
        "iconLeft",
        8.0,
        40.0,
    ),
    rule(
        Metric::CommandBarTextLeft,
        COMMAND_BAR,
        "textLeft",
        32.0,
        80.0,
    ),
    rule(
        Metric::CommandBarIconSize,
        COMMAND_BAR,
        "iconSize",
        10.0,
        24.0,
    ),
    rule(Metric::TooltipDelay, TOOLTIP, "delay", 0.0, 2.0),
    rule(Metric::TooltipFade, TOOLTIP, "fade", 0.0, 0.4),
    rule(Metric::TooltipText, TOOLTIP, "text", 10.0, 16.0),
    rule(Metric::TooltipMaxWidth, TOOLTIP, "maxWidth", 120.0, 640.0),
    rule(Metric::TooltipRadius, TOOLTIP, "radius", 0.0, 16.0),
    rule(Metric::TooltipPadding, TOOLTIP, "padding", 2.0, 16.0),
    rule(Metric::TooltipPaddingY, TOOLTIP, "paddingY", 0.0, 16.0),
    rule(
        Metric::TooltipPointerRadius,
        TOOLTIP,
        "pointerRadius",
        0.0,
        16.0,
    ),
    rule(Metric::FindBarHeight, FIND_BAR, "height", 24.0, 48.0),
    rule(Metric::FindBarRadius, FIND_BAR, "radius", 0.0, 16.0),
    rule(
        Metric::SmallWindowWidth,
        SMALL_WINDOW,
        "width",
        300.0,
        2400.0,
    ),
    rule(
        Metric::SmallWindowHeight,
        SMALL_WINDOW,
        "height",
        300.0,
        1600.0,
    ),
    rule(
        Metric::SmallWindowMinWidth,
        SMALL_WINDOW,
        "minWidth",
        200.0,
        900.0,
    ),
    rule(
        Metric::SmallWindowMinHeight,
        SMALL_WINDOW,
        "minHeight",
        200.0,
        900.0,
    ),
    rule(Metric::HoverCardDelay, HOVER_CARD, "delay", 0.0, 2.0),
    rule(Metric::SwitcherCard, TAB_SWITCHER, "card", 100.0, 240.0),
    rule(
        Metric::SwitcherCardHeight,
        TAB_SWITCHER,
        "cardHeight",
        80.0,
        200.0,
    ),
    rule(
        Metric::SwitcherCardRadius,
        TAB_SWITCHER,
        "radius",
        0.0,
        20.0,
    ),
    rule(Metric::SwitcherGap, TAB_SWITCHER, "gap", 0.0, 24.0),
    rule(Metric::SidebarRowText, SIDEBAR_TEXT, "row", 11.0, 18.0),
    rule(Metric::SidebarFieldText, SIDEBAR_TEXT, "field", 11.0, 18.0),
    rule(
        Metric::SidebarSpaceTitleText,
        SIDEBAR_TEXT,
        "spaceTitle",
        11.0,
        18.0,
    ),
    rule(
        Metric::HeaderButtonGlyph,
        HEADER_BUTTONS,
        "glyph",
        10.0,
        20.0,
    ),
    rule(
        Metric::ProfileDockNewGlyph,
        PROFILE_DOCK,
        "newGlyph",
        10.0,
        20.0,
    ),
    rule(
        Metric::HeaderButtonTrailing,
        HEADER_BUTTONS,
        "trailing",
        12.0,
        40.0,
    ),
    rule(Metric::PinnedMinWidth, None, "pinnedMinWidth", 32.0, 120.0),
    rule(
        Metric::CommandBarDividerInset,
        COMMAND_BAR,
        "dividerInset",
        0.0,
        40.0,
    ),
    rule(
        Metric::CommandBarIconTile,
        COMMAND_BAR,
        "iconTile",
        16.0,
        32.0,
    ),
    rule(
        Metric::CommandBarIconTileRadius,
        COMMAND_BAR,
        "iconTileRadius",
        0.0,
        12.0,
    ),
    rule(
        Metric::CommandBarRowWeight,
        COMMAND_BAR,
        "rowWeight",
        100.0,
        900.0,
    ),
    rule(Metric::CommandBarMaxRows, COMMAND_BAR, "maxRows", 1.0, 12.0),
    rule(Metric::FieldTextLeft, None, "fieldTextLeft", 4.0, 24.0),
    rule(Metric::FieldGap, None, "fieldGap", 0.0, 24.0),
    rule(Metric::NewTabGlyph, None, "newTabGlyph", 6.0, 24.0),
    rule(Metric::NewTabStroke, None, "newTabStroke", 0.5, 4.0),
    rule(Metric::ProfileDockEmoji, PROFILE_DOCK, "emoji", 8.0, 18.0),
];
const METRIC_BLOCKS: [&str; 11] = [
    "commandBar",
    "headerButtons",
    "profileDock",
    "peek",
    "splitView",
    "tooltip",
    "findBar",
    "smallWindow",
    "hoverCard",
    "tabSwitcher",
    "sidebarText",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProfileSwitcher {
    #[default]
    Automatic,
    Dots,
    Icons,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProfileTitle {
    #[default]
    Header,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LayoutOptions {
    pub profile_switcher: ProfileSwitcher,
    pub footer_new_button: bool,
    pub profile_title: ProfileTitle,
    pub hide_scroll_bar: bool,
    pub field_controls_always: bool,
    pub close_on_selected: bool,
    pub search_glyph: bool,
    pub nav_arrows: bool,
    pub balanced_pinned_rows: bool,
    pub command_bar_hint_in_field: bool,
    pub open_tab_host: bool,
    pub arrow_cursor: bool,
    pub quiet_field_host: bool,
    pub solid_space_divider: bool,
    pub vivid_space_icon: bool,
    pub tinted_dark_chrome: bool,
    pub derived_space_palette: bool,
    pub vibrant_material: bool,
    pub full_space_tint: bool,
    pub rename_tab_tooltip: bool,
    pub migration_banner: bool,
    pub toolbar_space_swipe: bool,
}

impl LayoutOptions {
    const fn packed(self) -> u32 {
        let switcher = match self.profile_switcher {
            ProfileSwitcher::Automatic => 0,
            ProfileSwitcher::Dots => 1,
            ProfileSwitcher::Icons => 2,
        };
        switcher
            | (self.footer_new_button as u32) << 2
            | (matches!(self.profile_title, ProfileTitle::List) as u32) << 3
            | (self.hide_scroll_bar as u32) << 4
            | (self.field_controls_always as u32) << 5
            | (self.close_on_selected as u32) << 6
            | (self.search_glyph as u32) << 7
            | (self.nav_arrows as u32) << 8
            | (self.balanced_pinned_rows as u32) << 9
            | (self.command_bar_hint_in_field as u32) << 10
            | (self.open_tab_host as u32) << 11
            | (self.arrow_cursor as u32) << 12
            | (self.quiet_field_host as u32) << 13
            | (self.solid_space_divider as u32) << 14
            | (self.vivid_space_icon as u32) << 15
            | (self.tinted_dark_chrome as u32) << 16
            | (self.derived_space_palette as u32) << 17
            | (self.vibrant_material as u32) << 18
            | (self.full_space_tint as u32) << 19
            | (self.rename_tab_tooltip as u32) << 20
            | (self.migration_banner as u32) << 21
            | (self.toolbar_space_swipe as u32) << 22
    }

    const fn unpacked(bits: u32) -> Self {
        LayoutOptions {
            profile_switcher: match bits & 0b11 {
                1 => ProfileSwitcher::Dots,
                2 => ProfileSwitcher::Icons,
                _ => ProfileSwitcher::Automatic,
            },
            footer_new_button: bits & (1 << 2) != 0,
            profile_title: if bits & (1 << 3) != 0 {
                ProfileTitle::List
            } else {
                ProfileTitle::Header
            },
            hide_scroll_bar: bits & (1 << 4) != 0,
            field_controls_always: bits & (1 << 5) != 0,
            close_on_selected: bits & (1 << 6) != 0,
            search_glyph: bits & (1 << 7) != 0,
            nav_arrows: bits & (1 << 8) != 0,
            balanced_pinned_rows: bits & (1 << 9) != 0,
            command_bar_hint_in_field: bits & (1 << 10) != 0,
            open_tab_host: bits & (1 << 11) != 0,
            arrow_cursor: bits & (1 << 12) != 0,
            quiet_field_host: bits & (1 << 13) != 0,
            solid_space_divider: bits & (1 << 14) != 0,
            vivid_space_icon: bits & (1 << 15) != 0,
            tinted_dark_chrome: bits & (1 << 16) != 0,
            derived_space_palette: bits & (1 << 17) != 0,
            vibrant_material: bits & (1 << 18) != 0,
            full_space_tint: bits & (1 << 19) != 0,
            rename_tab_tooltip: bits & (1 << 20) != 0,
            migration_banner: bits & (1 << 21) != 0,
            toolbar_space_swipe: bits & (1 << 22) != 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookMetrics {
    pub row_height: f32,
    pub row_gap: f32,
    pub pinned_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThemeLook {
    pub family: Option<String>,
    pub mono: String,
    pub sizes: [f32; 7],
    pub weights: [String; 4],
    pub metrics: LookMetrics,
    pub sidebar_width: Option<f32>,
    pub radii: BTreeMap<String, f32>,
    pub page_card_radius: Option<f32>,
    pub window_controls_x: Option<f32>,
    pub tuned: [Option<f32>; METRIC_COUNT],
    pub layout: LayoutOptions,
    pub hidden: Vec<String>,
    pub address_field_bottom: bool,
    pub new_tab: Option<String>,
    pub icons: BTreeMap<String, String>,
    pub space_presets: Vec<SpacePreset>,
    pub migration_banner: Option<MigrationBanner>,
    pub space_defaults: Option<SpaceDefaults>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpaceDefaults {
    pub intensity: Option<f64>,
    pub grain: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpacePreset {
    pub name: String,
    pub color: crate::color::RgbaColor,
    pub intensity: Option<f64>,
    pub grain: Option<f64>,
}

impl Default for ThemeLook {
    fn default() -> Self {
        ThemeLook {
            family: None,
            mono: MONO_FAMILY.to_owned(),
            sizes: TYPE_SIZES.map(|(_, size)| size.base_points()),
            weights: WEIGHTS.map(|(_, w)| w.to_owned()),
            metrics: LookMetrics {
                row_height: ROW_HEIGHT,
                row_gap: ROW_GAP,
                pinned_height: PINNED_HEIGHT,
            },
            sidebar_width: None,
            radii: RADII
                .iter()
                .map(|(k, v, _)| ((*k).to_owned(), *v))
                .collect(),
            page_card_radius: None,
            window_controls_x: None,
            tuned: [None; METRIC_COUNT],
            layout: LayoutOptions::default(),
            hidden: Vec::new(),
            address_field_bottom: false,
            new_tab: None,
            icons: BTreeMap::new(),
            space_presets: Vec::new(),
            migration_banner: None,
            space_defaults: None,
        }
    }
}

fn is_family(text: &str) -> bool {
    let n = text.chars().count();
    (1..=64).contains(&n)
        && !text.starts_with(char::is_whitespace)
        && !text.ends_with(char::is_whitespace)
}

fn is_symbol(text: &str) -> bool {
    !text.is_empty()
        && text.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn number(value: &Value, min: f32, max: f32) -> Option<f32> {
    value
        .as_f64()
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && *v >= min && *v <= max)
}

fn size_range(size: f32) -> (f32, f32) {
    ((size * 0.75).round(), (size * 1.6).round())
}

fn number_rule(min: f32, max: f32) -> String {
    format!("must be a number from {min} to {max}")
}

fn unknown(path: &str, key: &str, noun: &str, keys: &[&str]) -> String {
    format!("{path}.{key} isn't a {noun} key ({})", keys.join(", "))
}

fn quoted(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn parse_type(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = ["family", "mono", "scale", "sizes", "weights"];
    let mut scale = 1.0;
    let mut sizes = look.sizes;
    for (key, value) in block {
        let at = format!("{path}.{key}");
        match key.as_str() {
            "family" | "mono" => match value.as_str().filter(|t| is_family(t)) {
                Some(family) if key == "family" => look.family = Some(family.to_owned()),
                Some(family) => look.mono = family.to_owned(),
                None => report(format!(
                    "{at} must be a font family name (1 to 64 characters, no space at either end)"
                )),
            },
            "scale" => match number(value, 0.85, 1.3) {
                Some(v) => scale = v,
                None => report(format!("{at} {}", number_rule(0.85, 1.3))),
            },
            "sizes" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = TYPE_SIZES.iter().map(|(n, _)| *n).collect();
                for (name, v) in given {
                    match TYPE_SIZES.iter().position(|(n, _)| n == name) {
                        None => report(unknown(&at, name, "text size", &names)),
                        Some(index) => {
                            let (min, max) = size_range(TYPE_SIZES[index].1.base_points());
                            match number(v, min, max) {
                                Some(v) => sizes[index] = v,
                                None => report(format!("{at}.{name} {}", number_rule(min, max))),
                            }
                        }
                    }
                }
            }
            "weights" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = WEIGHTS.iter().map(|(n, _)| *n).collect();
                for (name, v) in given {
                    match WEIGHTS.iter().position(|(n, _)| n == name) {
                        None => report(unknown(&at, name, "weight", &names)),
                        Some(index) => {
                            let weight = match v {
                                Value::Number(n) => n.to_string(),
                                Value::String(s) => s.clone(),
                                _ => String::new(),
                            };
                            if FONT_WEIGHTS.contains(&weight.as_str()) {
                                look.weights[index] = weight;
                            } else {
                                report(format!(
                                    "{at}.{name} must be a weight from \"100\" to \"900\" in steps of 100"
                                ));
                            }
                        }
                    }
                }
            }
            _ => report(unknown(path, key, "type", &keys)),
        }
    }
    look.sizes = sizes.map(|size| (size * scale * 100.0).round() / 100.0);
}

fn parse_metrics(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = [
        "rowHeight",
        "rowGap",
        "pinnedHeight",
        "sidebarWidth",
        "windowControlsX",
        "radius",
        "sidebarInset",
        "rowFavicon",
        "rowTitleGap",
        "fieldHeight",
        "pinnedGap",
        "pinnedFavicon",
        "pinnedMinWidth",
        "fieldTextLeft",
        "fieldGap",
        "commandBar",
        "headerButtons",
        "profileDock",
        "peek",
        "splitView",
        "tooltip",
        "findBar",
        "smallWindow",
        "hoverCard",
        "tabSwitcher",
        "sidebarText",
    ];
    for (key, value) in block {
        let at = format!("{path}.{key}");
        let set = |min: f32, max: f32, report: &mut dyn FnMut(String)| -> Option<f32> {
            let got = number(value, min, max);
            if got.is_none() {
                report(format!("{at} {}", number_rule(min, max)));
            }
            got
        };
        match key.as_str() {
            "rowHeight" => {
                if let Some(v) = set(24.0, 56.0, report) {
                    look.metrics.row_height = v;
                }
            }
            "rowGap" => {
                if let Some(v) = set(0.0, 12.0, report) {
                    look.metrics.row_gap = v;
                }
            }
            "pinnedHeight" => {
                if let Some(v) = set(28.0, 72.0, report) {
                    look.metrics.pinned_height = v;
                }
            }
            "sidebarWidth" => {
                if let Some(v) = set(160.0, 400.0, report) {
                    look.sidebar_width = Some(v);
                }
            }
            "windowControlsX" => {
                let (min, max) = WINDOW_CONTROLS_X_RANGE;
                if let Some(v) = set(min, max, report) {
                    look.window_controls_x = Some(v);
                }
            }
            named if METRIC_BLOCKS.contains(&named) => {
                parse_metric_block(&at, named, value, look, report);
            }
            "radius" => {
                let Some(given) = value.as_object() else {
                    report(format!("{at} must be an object"));
                    continue;
                };
                let names: Vec<&str> = RADII
                    .iter()
                    .map(|(n, _, _)| *n)
                    .chain([PAGE_CARD, FLOATING])
                    .collect();
                for (name, v) in given {
                    if name == FLOATING {
                        tune(&format!("{at}.{name}"), RADIUS, name, v, look, report);
                        continue;
                    }
                    if name == PAGE_CARD {
                        match number(v, 0.0, PAGE_CARD_RADIUS_MAX) {
                            Some(v) => look.page_card_radius = Some(v),
                            None => report(format!(
                                "{at}.{name} {}",
                                number_rule(0.0, PAGE_CARD_RADIUS_MAX)
                            )),
                        }
                        continue;
                    }
                    match RADII.iter().find(|(n, _, _)| n == name) {
                        None => report(unknown(&at, name, "radius", &names)),
                        Some((_, _, max)) => match number(v, 0.0, *max) {
                            Some(v) => {
                                look.radii.insert(name.clone(), v);
                            }
                            None => report(format!("{at}.{name} {}", number_rule(0.0, *max))),
                        },
                    }
                }
            }
            single if find_rule(None, single).is_some() => {
                tune(&at, None, single, value, look, report);
            }
            _ => report(unknown(path, key, "metrics", &keys)),
        }
    }
}

fn find_rule(block: Option<&str>, key: &str) -> Option<&'static MetricRule> {
    METRIC_RULES
        .iter()
        .find(|rule| rule.block == block && rule.key == key)
}

fn tune(
    at: &str,
    block: Option<&str>,
    key: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(rule) = find_rule(block, key) else {
        return;
    };
    match number(value, rule.min, rule.max) {
        Some(v) => look.tuned[rule.metric as usize] = Some(v),
        None => report(format!("{at} {}", number_rule(rule.min, rule.max))),
    }
}

fn parse_metric_block(
    at: &str,
    block: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(given) = value.as_object() else {
        report(format!("{at} must be an object"));
        return;
    };
    let names: Vec<&str> = METRIC_RULES
        .iter()
        .filter(|rule| rule.block == Some(block))
        .map(|rule| rule.key)
        .collect();
    for (key, v) in given {
        if find_rule(Some(block), key).is_some() {
            tune(&format!("{at}.{key}"), Some(block), key, v, look, report);
        } else {
            report(unknown(at, key, block, &names));
        }
    }
}

fn parse_layout(
    path: &str,
    block: &Map<String, Value>,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let keys = [
        "hide",
        "addressField",
        "newTab",
        "profileSwitcher",
        "footerNewButton",
        "profileTitle",
        "fieldControls",
        "closeButton",
        "searchGlyph",
        "navGlyph",
        "pinnedRows",
        "commandBarHint",
        "openTabLabel",
        "pointerCursor",
        "fieldHost",
        "spaceDivider",
        "spaceIcon",
        "darkChrome",
        "spacePalette",
        "windowMaterial",
        "spaceTint",
        "tabTooltip",
        "migrationBanner",
        "toolbarSwipe",
    ];
    let places = PLACES.join(", ");
    for (key, value) in block {
        let at = format!("{path}.{key}");
        match key.as_str() {
            "profileSwitcher" => match value.as_str() {
                Some("dots") => look.layout.profile_switcher = ProfileSwitcher::Dots,
                Some("icons") => look.layout.profile_switcher = ProfileSwitcher::Icons,
                _ => report(format!("{at} must be one of dots, icons")),
            },
            "footerNewButton" => match value.as_bool() {
                Some(on) => look.layout.footer_new_button = on,
                None => report(format!("{at} must be true or false")),
            },
            "profileTitle" => match value.as_str() {
                Some("header") => look.layout.profile_title = ProfileTitle::Header,
                Some("list") => look.layout.profile_title = ProfileTitle::List,
                _ => report(format!("{at} must be one of header, list")),
            },
            "fieldControls" => match value.as_str() {
                Some("hover") => look.layout.field_controls_always = false,
                Some("always") => look.layout.field_controls_always = true,
                _ => report(format!("{at} must be one of hover, always")),
            },
            "closeButton" => match value.as_str() {
                Some("hover") => look.layout.close_on_selected = false,
                Some("selected") => look.layout.close_on_selected = true,
                _ => report(format!("{at} must be one of hover, selected")),
            },
            "searchGlyph" => match value.as_bool() {
                Some(on) => look.layout.search_glyph = on,
                None => report(format!("{at} must be true or false")),
            },
            "navGlyph" => match value.as_str() {
                Some("chevron") => look.layout.nav_arrows = false,
                Some("arrow") => look.layout.nav_arrows = true,
                _ => report(format!("{at} must be one of chevron, arrow")),
            },
            "pinnedRows" => match value.as_str() {
                Some("fill") => look.layout.balanced_pinned_rows = false,
                Some("balanced") => look.layout.balanced_pinned_rows = true,
                _ => report(format!("{at} must be one of fill, balanced")),
            },
            "commandBarHint" => match value.as_str() {
                Some("row") => look.layout.command_bar_hint_in_field = false,
                Some("field") => look.layout.command_bar_hint_in_field = true,
                _ => report(format!("{at} must be one of row, field")),
            },
            "openTabLabel" => match value.as_str() {
                Some("action") => look.layout.open_tab_host = false,
                Some("host") => look.layout.open_tab_host = true,
                _ => report(format!("{at} must be one of action, host")),
            },
            "fieldHost" => match value.as_str() {
                Some("strong") => look.layout.quiet_field_host = false,
                Some("quiet") => look.layout.quiet_field_host = true,
                _ => report(format!("{at} must be one of strong, quiet")),
            },
            "spaceDivider" => match value.as_str() {
                Some("dashed") => look.layout.solid_space_divider = false,
                Some("solid") => look.layout.solid_space_divider = true,
                _ => report(format!("{at} must be one of dashed, solid")),
            },
            "spaceIcon" => match value.as_str() {
                Some("muted") => look.layout.vivid_space_icon = false,
                Some("vivid") => look.layout.vivid_space_icon = true,
                _ => report(format!("{at} must be one of muted, vivid")),
            },
            "darkChrome" => match value.as_str() {
                Some("dark") => look.layout.tinted_dark_chrome = false,
                Some("tinted") => look.layout.tinted_dark_chrome = true,
                _ => report(format!("{at} must be one of dark, tinted")),
            },
            "spacePalette" => match value.as_str() {
                Some("stock") => look.layout.derived_space_palette = false,
                Some("derived") => look.layout.derived_space_palette = true,
                _ => report(format!("{at} must be one of stock, derived")),
            },
            "windowMaterial" => match value.as_str() {
                Some("hud") => look.layout.vibrant_material = false,
                Some("vibrant") => look.layout.vibrant_material = true,
                _ => report(format!("{at} must be one of hud, vibrant")),
            },
            "spaceTint" => match value.as_str() {
                Some("stock") => look.layout.full_space_tint = false,
                Some("full") => look.layout.full_space_tint = true,
                _ => report(format!("{at} must be one of stock, full")),
            },
            "tabTooltip" => match value.as_str() {
                Some("address") => look.layout.rename_tab_tooltip = false,
                Some("rename") => look.layout.rename_tab_tooltip = true,
                _ => report(format!("{at} must be one of address, rename")),
            },
            "toolbarSwipe" => match value.as_str() {
                Some("none") => look.layout.toolbar_space_swipe = false,
                Some("spaces") => look.layout.toolbar_space_swipe = true,
                _ => report(format!("{at} must be one of none, spaces")),
            },
            "migrationBanner" => match value {
                Value::Bool(false) => {
                    look.layout.migration_banner = false;
                    look.migration_banner = None;
                }
                Value::Object(fields) => match MigrationBanner::parse(fields) {
                    Ok(banner) => {
                        look.layout.migration_banner = true;
                        look.migration_banner = Some(banner);
                    }
                    Err(problem) => report(format!("{at}.{problem}")),
                },
                _ => report(format!("{at} must be false or an object")),
            },
            "pointerCursor" => match value.as_bool() {
                Some(on) => look.layout.arrow_cursor = !on,
                None => report(format!("{at} must be true or false")),
            },
            "hide" => {
                let Some(parts) = value.as_array() else {
                    report(format!(
                        "{at} must be a list of parts ({})",
                        CHROME_PARTS.join(", ")
                    ));
                    continue;
                };
                look.hidden.clear();
                for part in parts {
                    match part.as_str().filter(|p| CHROME_PARTS.contains(p)) {
                        Some(part) => {
                            look.layout.hide_scroll_bar |= part == "scrollBar";
                            look.hidden.push(part.to_owned());
                        }
                        None => report(format!(
                            "{at} has {}, which isn't a part ({})",
                            quoted(part),
                            CHROME_PARTS.join(", ")
                        )),
                    }
                }
            }
            "addressField" | "newTab" => match value.as_str().filter(|p| PLACES.contains(p)) {
                Some(place) if key == "addressField" => {
                    look.address_field_bottom = place == "bottom"
                }
                Some(place) => look.new_tab = Some(place.to_owned()),
                None => report(format!("{at} must be one of {places}")),
            },
            _ => report(unknown(path, key, "layout", &keys)),
        }
    }
}

fn parse_icons(path: &str, value: &Value, look: &mut ThemeLook, report: &mut dyn FnMut(String)) {
    let Some(given) = value.as_object() else {
        report(format!("{path} must be an object of SF Symbol names"));
        return;
    };
    for (name, replacement) in given {
        if !is_symbol(name) {
            report(format!(
                "{path} has {}, which isn't an SF Symbol name (lowercase letters, digits and dots)",
                quoted(&Value::String(name.clone()))
            ));
        } else if let Some(replacement) = replacement.as_str().filter(|r| is_symbol(r)) {
            look.icons.insert(name.clone(), replacement.to_owned());
        } else {
            report(format!(
                "{path}.{name} must be an SF Symbol name (lowercase letters, digits and dots)"
            ));
        }
    }
}

fn parse_space_presets(
    path: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(list) = value.as_array() else {
        report(format!("{path} must be a list of {{name, color}} objects"));
        return;
    };
    if list.len() > MAX_SPACE_PRESETS {
        report(format!(
            "{path} has {} entries; the first {MAX_SPACE_PRESETS} are used",
            list.len()
        ));
    }
    let unit = |entry: &Map<String, Value>, key: &str, at: &str, report: &mut dyn FnMut(String)| {
        let value = entry.get(key)?;
        match value.as_f64().filter(|v| (0.0..=1.0).contains(v)) {
            Some(v) => Some(v),
            None => {
                report(format!("{at}.{key} must be a number from 0 to 1"));
                None
            }
        }
    };
    for (index, item) in list.iter().take(MAX_SPACE_PRESETS).enumerate() {
        let at = format!("{path}[{index}]");
        let Some(entry) = item.as_object() else {
            report(format!("{at} must be an object with name and color"));
            continue;
        };
        if let Some(extra) = entry
            .keys()
            .find(|k| !matches!(k.as_str(), "name" | "color" | "intensity" | "grain"))
        {
            report(format!("{at} has an unknown key {extra}"));
        }
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| SPACE_PRESET_NAME.contains(&n.chars().count()));
        let color = entry
            .get("color")
            .and_then(Value::as_str)
            .and_then(crate::color::RgbaColor::parse_hex_rgb);
        let intensity = unit(entry, "intensity", &at, report);
        let grain = unit(entry, "grain", &at, report);
        match (name, color) {
            (Some(name), Some(color)) => look.space_presets.push(SpacePreset {
                name: name.to_owned(),
                color,
                intensity,
                grain,
            }),
            (None, _) => report(format!("{at}.name must be 1 to 24 characters")),
            (_, None) => report(format!("{at}.color must be a #RRGGBB colour")),
        }
    }
}

fn parse_space_defaults(
    path: &str,
    value: &Value,
    look: &mut ThemeLook,
    report: &mut dyn FnMut(String),
) {
    let Some(block) = value.as_object() else {
        report(format!("{path} must be an object with intensity and grain"));
        return;
    };
    let mut defaults = SpaceDefaults::default();
    for (key, value) in block {
        let slot = match key.as_str() {
            "intensity" => &mut defaults.intensity,
            "grain" => &mut defaults.grain,
            _ => {
                report(format!("{path} has an unknown key {key}"));
                continue;
            }
        };
        match value.as_f64().filter(|v| (0.0..=1.0).contains(v)) {
            Some(v) => *slot = Some(v),
            None => report(format!("{path}.{key} must be a number from 0 to 1")),
        }
    }
    if defaults != SpaceDefaults::default() {
        look.space_defaults = Some(defaults);
    }
}

pub fn space_defaults() -> Option<SpaceDefaults> {
    with_look(|look| look.and_then(|l| l.space_defaults))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MigrationDeadline {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl MigrationDeadline {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
            return None;
        }
        let deadline = MigrationDeadline {
            year: year.parse().ok()?,
            month: month.parse().ok()?,
            day: day.parse().ok()?,
        };
        let days_in_month = match deadline.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if deadline.year % 4 == 0
                && (deadline.year % 100 != 0 || deadline.year % 400 == 0) =>
            {
                29
            }
            2 => 28,
            _ => return None,
        };
        (1..=days_in_month)
            .contains(&deadline.day)
            .then_some(deadline)
    }
}

pub const BANNER_TEXT_LIMIT: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BannerColors {
    pub fill: RgbaColor,
    pub badge_top: RgbaColor,
    pub badge_bottom: RgbaColor,
    pub badge_seam: RgbaColor,
    pub text: RgbaColor,
    pub unit: RgbaColor,
    pub detail: RgbaColor,
    pub link: RgbaColor,
    pub button: RgbaColor,
    pub button_text: RgbaColor,
}

impl Default for BannerColors {
    fn default() -> Self {
        BannerColors {
            fill: RgbaColor::hex(0x3A3D44),
            badge_top: RgbaColor::hex(0x2A2C31),
            badge_bottom: RgbaColor::hex(0x1F2125),
            badge_seam: RgbaColor::hex(0x18191C),
            text: RgbaColor::WHITE,
            unit: RgbaColor::hexa(0xFFFFFFB3),
            detail: RgbaColor::hexa(0xFFFFFFB3),
            link: RgbaColor::hexa(0xFFFFFFE6),
            button: RgbaColor::WHITE,
            button_text: RgbaColor::hex(0x141414),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MigrationBanner {
    pub until: Option<MigrationDeadline>,
    pub title: String,
    pub title_one_day: Option<String>,
    pub detail: Option<String>,
    pub unit: Option<String>,
    pub unit_one_day: Option<String>,
    pub button: Option<String>,
    pub colors: BannerColors,
}

const BANNER_KEYS: [&str; 8] = [
    "until",
    "title",
    "titleOneDay",
    "detail",
    "unit",
    "unitOneDay",
    "button",
    "colors",
];

const BANNER_COLOR_KEYS: [&str; 10] = [
    "fill",
    "badgeTop",
    "badgeBottom",
    "badgeSeam",
    "text",
    "unit",
    "detail",
    "link",
    "button",
    "buttonText",
];

impl MigrationBanner {
    pub fn parse(fields: &Map<String, Value>) -> Result<Self, String> {
        if let Some(key) = fields
            .keys()
            .find(|key| !BANNER_KEYS.contains(&key.as_str()))
        {
            return Err(format!("{key} is not one of {}", BANNER_KEYS.join(", ")));
        }
        let text = |key: &str| -> Result<Option<String>, String> {
            match fields.get(key) {
                None => Ok(None),
                Some(Value::String(text))
                    if !text.trim().is_empty() && text.chars().count() <= BANNER_TEXT_LIMIT =>
                {
                    Ok(Some(text.clone()))
                }
                Some(_) => Err(format!("{key} must be 1 to {BANNER_TEXT_LIMIT} characters")),
            }
        };
        let until = match fields.get("until") {
            None => None,
            Some(value) => Some(
                value
                    .as_str()
                    .and_then(MigrationDeadline::parse)
                    .ok_or_else(|| "until must be a YYYY-MM-DD date".to_owned())?,
            ),
        };
        let title = text("title")?.ok_or_else(|| "title is required".to_owned())?;
        let mut colors = BannerColors::default();
        if let Some(value) = fields.get("colors") {
            let block = value
                .as_object()
                .ok_or_else(|| "colors must be an object".to_owned())?;
            for (key, value) in block {
                let slot = match key.as_str() {
                    "fill" => &mut colors.fill,
                    "badgeTop" => &mut colors.badge_top,
                    "badgeBottom" => &mut colors.badge_bottom,
                    "badgeSeam" => &mut colors.badge_seam,
                    "text" => &mut colors.text,
                    "unit" => &mut colors.unit,
                    "detail" => &mut colors.detail,
                    "link" => &mut colors.link,
                    "button" => &mut colors.button,
                    "buttonText" => &mut colors.button_text,
                    _ => {
                        return Err(format!(
                            "colors.{key} is not one of {}",
                            BANNER_COLOR_KEYS.join(", ")
                        ));
                    }
                };
                *slot = value
                    .as_str()
                    .and_then(RgbaColor::parse)
                    .ok_or_else(|| format!("colors.{key} must be a color"))?;
            }
        }
        Ok(MigrationBanner {
            until,
            title,
            title_one_day: text("titleOneDay")?,
            detail: text("detail")?,
            unit: text("unit")?,
            unit_one_day: text("unitOneDay")?,
            button: text("button")?,
            colors,
        })
    }
}

pub fn migration_banner() -> Option<MigrationBanner> {
    with_look(|look| look.and_then(|l| l.migration_banner.clone()))
}

pub fn space_presets() -> Option<Vec<SpacePreset>> {
    with_look(|look| {
        look.map(|l| l.space_presets.clone())
            .filter(|presets| !presets.is_empty())
    })
}

pub fn parse_look(
    file: &str,
    doc: &Map<String, Value>,
    problems: &mut Vec<String>,
) -> Option<ThemeLook> {
    let mut look = ThemeLook::default();
    apply_look(&mut look, doc, |problem| {
        problems.push(format!("{file}: {problem}"))
    });
    (look != ThemeLook::default()).then_some(look)
}

pub(crate) fn apply_look(
    look: &mut ThemeLook,
    doc: &Map<String, Value>,
    mut report: impl FnMut(String),
) {
    for key in LOOK_KEYS {
        let Some(value) = doc.get(key) else {
            continue;
        };
        if key == "icons" {
            parse_icons(key, value, look, &mut report);
            continue;
        }
        if key == "spacePresets" {
            parse_space_presets(key, value, look, &mut report);
            continue;
        }
        if key == "spaceDefaults" {
            parse_space_defaults(key, value, look, &mut report);
            continue;
        }
        let Some(block) = value.as_object() else {
            report(format!("{key} must be an object"));
            continue;
        };
        match key {
            "type" => parse_type(key, block, look, &mut report),
            "metrics" => parse_metrics(key, block, look, &mut report),
            _ => parse_layout(key, block, look, &mut report),
        }
    }
}

#[derive(Default)]
struct Looks {
    base: Option<ThemeLook>,
    plugin: crate::plugin_style::Style,
    effective: Option<ThemeLook>,
}

impl Looks {
    fn publish(&mut self) {
        self.effective = self.plugin.apply(self.base.as_ref());
        let look = self.effective.as_ref();
        publish_radii(look);
        publish_sizes(look);
        publish_optional(&PAGE_CARD_RADIUS, look.and_then(|l| l.page_card_radius));
        publish_optional(&WINDOW_CONTROLS_X, look.and_then(|l| l.window_controls_x));
        publish_tuned(look);
    }
}

static ACTIVE: std::sync::LazyLock<RwLock<Looks>> = std::sync::LazyLock::new(Default::default);

pub(crate) fn set_plugin_style(style: crate::plugin_style::Style) {
    let mut active = ACTIVE.write().unwrap_or_else(|p| p.into_inner());
    if active.plugin != style {
        style.publish_scales();
        active.plugin = style;
        active.publish();
    }
}

pub fn configured_width() -> Option<f32> {
    crate::dev_tokens::value(crate::dev_tokens::TokenSlot::MetricsSidebarWidth).or_else(|| {
        ACTIVE
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .base
            .as_ref()?
            .sidebar_width
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ThreadLook {
    #[default]
    Inherit,
    Clear,
    Override(Box<ThemeLook>),
}

impl ThreadLook {
    pub fn from_override(look: Option<ThemeLook>) -> Self {
        match look {
            Some(look) => Self::Override(Box::new(look)),
            None => Self::Clear,
        }
    }
}

thread_local! {
    static THREAD_LOOK: std::cell::RefCell<ThreadLook> =
        const { std::cell::RefCell::new(ThreadLook::Inherit) };
}

pub fn set_thread_look(look: ThreadLook) {
    THREAD_LOOK.with(|cell| *cell.borrow_mut() = look);
}

fn with_look<R>(read: impl FnOnce(Option<&ThemeLook>) -> R) -> R {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => read(Some(look)),
        ThreadLook::Clear => read(None),
        ThreadLook::Inherit => read(
            ACTIVE
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .effective
                .as_ref(),
        ),
    })
}
static RADII_SET: [AtomicU32; 7] = [const { AtomicU32::new(UNTHEMED) }; 7];
static SIZES_SET: [AtomicU32; 7] = [const { AtomicU32::new(UNTHEMED) }; 7];

fn publish_sizes(look: Option<&ThemeLook>) {
    for (index, (_, size)) in TYPE_SIZES.iter().enumerate() {
        let themed = look
            .map(|l| l.sizes[index])
            .filter(|v| (v - size.base_points()).abs() > f32::EPSILON);
        SIZES_SET[index].store(themed.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
    }
}

pub fn themed_points(size: TypeSize) -> Option<f32> {
    let index = TYPE_SIZES.iter().position(|(_, s)| *s == size)?;
    let bits = SIZES_SET[index].load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

pub fn ui_family() -> Option<String> {
    with_look(|look| look?.family.clone())
}

pub fn mono_family() -> String {
    with_look(|look| look.map_or_else(|| MONO_FAMILY.to_owned(), |l| l.mono.clone()))
}
const UNTHEMED: u32 = u32::MAX;

fn publish_radii(look: Option<&ThemeLook>) {
    for (index, (name, base, _)) in RADII.iter().enumerate() {
        let themed = look
            .and_then(|l| l.radii.get(*name).copied())
            .filter(|v| (v - base).abs() > f32::EPSILON);
        RADII_SET[index].store(themed.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
    }
}

pub fn themed_radius(name: &str) -> Option<f32> {
    if let Some(radius) = crate::plugin_overlay::radius(name) {
        return Some(radius);
    }
    let index = RADII.iter().position(|(n, _, _)| *n == name)?;
    let bits = RADII_SET[index].load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

static PAGE_CARD_RADIUS: AtomicU32 = AtomicU32::new(UNTHEMED);
static WINDOW_CONTROLS_X: AtomicU32 = AtomicU32::new(UNTHEMED);

fn publish_optional(at: &AtomicU32, value: Option<f32>) {
    at.store(value.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
}

fn published(at: &AtomicU32) -> Option<f32> {
    let bits = at.load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

fn thread_or_published(
    read: impl FnOnce(&ThemeLook) -> Option<f32>,
    at: &AtomicU32,
) -> Option<f32> {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => read(look),
        ThreadLook::Clear => None,
        ThreadLook::Inherit => published(at),
    })
}

pub fn page_card_radius() -> Option<f32> {
    thread_or_published(|look| look.page_card_radius, &PAGE_CARD_RADIUS)
}

pub fn window_controls_x() -> Option<f32> {
    thread_or_published(|look| look.window_controls_x, &WINDOW_CONTROLS_X)
}

static TUNED: [AtomicU32; METRIC_COUNT] = [const { AtomicU32::new(UNTHEMED) }; METRIC_COUNT];
static LAYOUT_OPTIONS: AtomicU32 = AtomicU32::new(LayoutOptions::default_packed());

impl LayoutOptions {
    const fn default_packed() -> u32 {
        LayoutOptions {
            profile_switcher: ProfileSwitcher::Automatic,
            footer_new_button: false,
            profile_title: ProfileTitle::Header,
            hide_scroll_bar: false,
            field_controls_always: false,
            close_on_selected: false,
            search_glyph: false,
            nav_arrows: false,
            balanced_pinned_rows: false,
            command_bar_hint_in_field: false,
            open_tab_host: false,
            arrow_cursor: false,
            quiet_field_host: false,
            solid_space_divider: false,
            vivid_space_icon: false,
            tinted_dark_chrome: false,
            derived_space_palette: false,
            vibrant_material: false,
            full_space_tint: false,
            rename_tab_tooltip: false,
            migration_banner: false,
            toolbar_space_swipe: false,
        }
        .packed()
    }
}

fn publish_tuned(look: Option<&ThemeLook>) {
    for (index, at) in TUNED.iter().enumerate() {
        publish_optional(at, look.and_then(|l| l.tuned[index]));
    }
    LAYOUT_OPTIONS.store(
        look.map_or_else(LayoutOptions::default, |l| l.layout)
            .packed(),
        Ordering::Relaxed,
    );
}

pub fn metric(metric: Metric) -> Option<f32> {
    let index = metric as usize;
    thread_or_published(|look| look.tuned[index], &TUNED[index])
}

pub fn layout_options() -> LayoutOptions {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => look.layout,
        ThreadLook::Clear => LayoutOptions::default(),
        ThreadLook::Inherit => LayoutOptions::unpacked(LAYOUT_OPTIONS.load(Ordering::Relaxed)),
    })
}

pub fn radius_limits() -> impl Iterator<Item = (&'static str, f32)> {
    RADII.iter().map(|(name, _, max)| (*name, *max))
}

pub fn set_active_look(look: Option<ThemeLook>) -> bool {
    let look = look.filter(|l| *l != ThemeLook::default());
    let mut active = ACTIVE.write().unwrap_or_else(|p| p.into_inner());
    if active.base == look {
        return false;
    }
    active.base = look;
    active.publish();
    crate::theme_file::bump_revision();
    true
}

pub fn active_look() -> Option<ThemeLook> {
    with_look(|look| look.cloned())
}

pub fn hides(part: &str) -> bool {
    with_look(|look| look.is_some_and(|l| l.hidden.iter().any(|h| h == part)))
}

pub fn address_field_bottom() -> bool {
    with_look(|look| look.is_some_and(|l| l.address_field_bottom))
}

pub fn new_tab_at_top() -> Option<bool> {
    with_look(|look| look?.new_tab.as_ref().map(|place| place == "top"))
}

pub fn themed_metrics() -> Option<LookMetrics> {
    crate::dev_tokens::metrics_over(with_look(|look| look.map(|l| l.metrics)))
}

pub fn home_sidebar_width() -> f32 {
    crate::dev_tokens::value(crate::dev_tokens::TokenSlot::MetricsSidebarWidth)
        .or_else(|| with_look(|look| look?.sidebar_width))
        .map_or(crate::layout::DEFAULT_SIDEBAR_WIDTH, f32::round)
}

#[cfg(test)]
mod tests {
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
        let (look, _) =
            parsed(json!({"metrics": {"windowControlsX": 20, "radius": {"pageCard": 6}}}));
        set_thread_look(ThreadLook::from_override(look));
        let themed = (page_card_radius(), window_controls_x());
        set_thread_look(ThreadLook::Inherit);
        assert_eq!(themed, (Some(6.0), Some(20.0)));
    }

    #[test]
    fn the_active_look_publishes_the_page_card_radius_and_window_controls_x() {
        let _guard = isolated_active_look();
        assert_eq!((page_card_radius(), window_controls_x()), (None, None));
        let (look, _) =
            parsed(json!({"metrics": {"windowControlsX": 22, "radius": {"pageCard": 0}}}));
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
        assert!(!layout_options().hide_scroll_bar);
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
        assert!(!layout_options().hide_scroll_bar);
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
                hide_scroll_bar: true,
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
                field_controls_always: true,
                close_on_selected: true,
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
        assert!(!layout.field_controls_always);
        assert!(!layout.close_on_selected);
        assert!(!layout.search_glyph);
        let defaults = LayoutOptions::default();
        assert!(!defaults.field_controls_always);
        assert!(!defaults.close_on_selected);
        assert!(!defaults.search_glyph);
    }

    #[test]
    fn the_nav_glyph_key_picks_arrows_and_defaults_to_chevrons() {
        assert!(!LayoutOptions::default().nav_arrows);
        let (look, problems) = parsed(json!({"layout": {"navGlyph": "arrow"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            look.expect("a look").layout,
            LayoutOptions {
                nav_arrows: true,
                ..LayoutOptions::default()
            }
        );
        let (look, problems) = parsed(json!({"layout": {"navGlyph": "chevron"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.nav_arrows));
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
        assert!(!LayoutOptions::default().balanced_pinned_rows);
        let (look, problems) = parsed(json!({"layout": {"pinnedRows": "balanced"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            look.expect("a look").layout,
            LayoutOptions {
                balanced_pinned_rows: true,
                ..LayoutOptions::default()
            }
        );
        let (look, problems) = parsed(json!({"layout": {"pinnedRows": "fill"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.balanced_pinned_rows));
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
        assert!(!defaults.command_bar_hint_in_field);
        assert!(!defaults.open_tab_host);
        let (look, problems) =
            parsed(json!({"layout": {"commandBarHint": "field", "openTabLabel": "host"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            look.expect("a look").layout,
            LayoutOptions {
                command_bar_hint_in_field: true,
                open_tab_host: true,
                ..LayoutOptions::default()
            }
        );
        let (look, problems) =
            parsed(json!({"layout": {"commandBarHint": "row", "openTabLabel": "action"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| look.layout == LayoutOptions::default()));
        let (look, problems) =
            parsed(json!({"layout": {"commandBarHint": 1, "openTabLabel": "url"}}));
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
        assert!(!LayoutOptions::default().arrow_cursor);
        let (look, problems) = parsed(json!({"layout": {"pointerCursor": false}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            look.expect("a look").layout,
            LayoutOptions {
                arrow_cursor: true,
                ..LayoutOptions::default()
            }
        );
        let (look, problems) = parsed(json!({"layout": {"pointerCursor": true}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.arrow_cursor));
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
        assert!(!defaults.quiet_field_host);
        assert!(!defaults.solid_space_divider);
        let (look, problems) =
            parsed(json!({"layout": {"fieldHost": "quiet", "spaceDivider": "solid"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            look.expect("a look").layout,
            LayoutOptions {
                quiet_field_host: true,
                solid_space_divider: true,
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
        assert!(!LayoutOptions::default().tinted_dark_chrome);
        let (look, problems) = parsed(json!({"layout": {"darkChrome": "tinted"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.tinted_dark_chrome);
        let (look, problems) = parsed(json!({"layout": {"darkChrome": "dark"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.tinted_dark_chrome));
        let (look, problems) = parsed(json!({"layout": {"darkChrome": true}}));
        assert!(look.is_none());
        assert_eq!(
            problems,
            vec!["t.json: layout.darkChrome must be one of dark, tinted".to_owned()]
        );
    }

    #[test]
    fn the_space_icon_key_defaults_to_muted() {
        assert!(!LayoutOptions::default().vivid_space_icon);
        let (look, problems) = parsed(json!({"layout": {"spaceIcon": "vivid"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.vivid_space_icon);
        let (look, problems) = parsed(json!({"layout": {"spaceIcon": "muted"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.vivid_space_icon));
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
        assert!(!LayoutOptions::default().full_space_tint);
        let (look, problems) = parsed(json!({"layout": {"spaceTint": "full"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.full_space_tint);
        let (look, problems) = parsed(json!({"layout": {"spaceTint": "solid"}}));
        assert!(look.is_none_or(|look| !look.layout.full_space_tint));
        assert_eq!(
            problems,
            vec!["t.json: layout.spaceTint must be one of stock, full".to_owned()]
        );
    }

    #[test]
    fn the_window_material_stays_hud_until_a_theme_asks_for_vibrant() {
        assert!(!LayoutOptions::default().vibrant_material);
        let (look, problems) = parsed(json!({"layout": {"windowMaterial": "vibrant"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.vibrant_material);
        let (look, problems) = parsed(json!({"layout": {"windowMaterial": "glass"}}));
        assert!(look.is_none_or(|look| !look.layout.vibrant_material));
        assert_eq!(
            problems,
            vec!["t.json: layout.windowMaterial must be one of hud, vibrant".to_owned()]
        );
    }

    #[test]
    fn the_space_palette_key_defaults_to_stock() {
        assert!(!LayoutOptions::default().derived_space_palette);
        let (look, problems) = parsed(json!({"layout": {"spacePalette": "derived"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.derived_space_palette);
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
        assert!(!LayoutOptions::default().toolbar_space_swipe);
        let (look, problems) = parsed(json!({"layout": {"toolbarSwipe": "none"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.toolbar_space_swipe));
        let (look, problems) = parsed(json!({"layout": {"toolbarSwipe": "spaces"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.toolbar_space_swipe);
        let (_, problems) = parsed(json!({"layout": {"toolbarSwipe": true}}));
        assert_eq!(
            problems,
            vec!["t.json: layout.toolbarSwipe must be one of none, spaces".to_owned()]
        );
    }

    #[test]
    fn the_tab_tooltip_key_defaults_to_the_address() {
        assert!(!LayoutOptions::default().rename_tab_tooltip);
        let (look, problems) = parsed(json!({"layout": {"tabTooltip": "address"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.is_none_or(|look| !look.layout.rename_tab_tooltip));
        let (look, problems) = parsed(json!({"layout": {"tabTooltip": "rename"}}));
        assert!(problems.is_empty(), "{problems:?}");
        assert!(look.expect("a look").layout.rename_tab_tooltip);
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
    fn layout_options_survive_packing() {
        for switcher in [
            ProfileSwitcher::Automatic,
            ProfileSwitcher::Dots,
            ProfileSwitcher::Icons,
        ] {
            for bits in 0..2097152u32 {
                let options = LayoutOptions {
                    profile_switcher: switcher,
                    footer_new_button: bits & 1 != 0,
                    profile_title: if bits & 2 != 0 {
                        ProfileTitle::List
                    } else {
                        ProfileTitle::Header
                    },
                    hide_scroll_bar: bits & 4 != 0,
                    field_controls_always: bits & 8 != 0,
                    close_on_selected: bits & 16 != 0,
                    search_glyph: bits & 32 != 0,
                    nav_arrows: bits & 64 != 0,
                    balanced_pinned_rows: bits & 128 != 0,
                    command_bar_hint_in_field: bits & 256 != 0,
                    open_tab_host: bits & 512 != 0,
                    arrow_cursor: bits & 1024 != 0,
                    quiet_field_host: bits & 2048 != 0,
                    solid_space_divider: bits & 4096 != 0,
                    vivid_space_icon: bits & 8192 != 0,
                    tinted_dark_chrome: bits & 16384 != 0,
                    derived_space_palette: bits & 32768 != 0,
                    vibrant_material: bits & 65536 != 0,
                    full_space_tint: bits & 131072 != 0,
                    rename_tab_tooltip: bits & 262144 != 0,
                    migration_banner: bits & 524288 != 0,
                    toolbar_space_swipe: bits & 1048576 != 0,
                };
                assert_eq!(LayoutOptions::unpacked(options.packed()), options);
            }
        }
        assert_eq!(
            LayoutOptions::unpacked(LayoutOptions::default_packed()),
            LayoutOptions::default()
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
}
