use std::collections::BTreeMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Map, Value};

use crate::color::RgbaColor;
use crate::tokens::TypeSize;

mod active;
mod banner;
mod layout_options;
mod metrics;
mod parse;

pub use active::*;
pub use banner::*;
pub use layout_options::*;
pub use metrics::*;
pub use parse::*;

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
const FLOATING: &str = "floating";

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

#[cfg(test)]
mod tests;
