use std::collections::HashMap;

use gpui::{Hsla, SharedString};

use super::sanitize_color;

#[derive(Clone, Debug, PartialEq)]
pub struct ThemePalette {
    tokens: HashMap<SharedString, Hsla>,
}

impl ThemePalette {
    pub const TOKENS: &'static [&'static str] = &[
        "background",
        "window",
        "surface",
        "surface-hover",
        "elevated",
        "foreground",
        "muted",
        "accent",
        "accent-foreground",
        "border",
        "subtle",
        "danger",
        "warning",
        "success",
    ];

    pub fn empty() -> Self {
        Self {
            tokens: HashMap::new(),
        }
    }

    pub fn dark() -> Self {
        Self::from_hex(&[
            ("background", 0x1e1e2eff),
            ("window", 0x1e1e2eff),
            ("surface", 0x262637ff),
            ("surface-hover", 0x30304aff),
            ("elevated", 0x2d2d42ff),
            ("foreground", 0xe6e6f0ff),
            ("muted", 0x9a9ab0ff),
            ("accent", 0x7aa2f7ff),
            ("accent-foreground", 0x10101aff),
            ("border", 0x3a3a52ff),
            ("subtle", 0x2e2e44ff),
            ("danger", 0xf7768eff),
            ("warning", 0xe0af68ff),
            ("success", 0x9ece6aff),
        ])
    }

    pub fn light() -> Self {
        Self::from_hex(&[
            ("background", 0xffffffff),
            ("window", 0xffffffff),
            ("surface", 0xf4f4f7ff),
            ("surface-hover", 0xe9e9eeff),
            ("elevated", 0xffffffff),
            ("foreground", 0x1c1c24ff),
            ("muted", 0x6b6b7bff),
            ("accent", 0x2f6fedff),
            ("accent-foreground", 0xffffffff),
            ("border", 0xd9d9e0ff),
            ("subtle", 0xececf1ff),
            ("danger", 0xd23c55ff),
            ("warning", 0xb7791fff),
            ("success", 0x2f855aff),
        ])
    }

    fn from_hex(entries: &[(&'static str, u32)]) -> Self {
        let tokens = entries
            .iter()
            .map(|(name, hex)| (SharedString::new_static(name), Hsla::from(gpui::rgba(*hex))))
            .collect();
        Self { tokens }
    }

    pub fn with(mut self, name: impl Into<SharedString>, color: impl Into<Hsla>) -> Self {
        self.set(name, color);
        self
    }

    pub fn set(&mut self, name: impl Into<SharedString>, color: impl Into<Hsla>) {
        self.tokens
            .insert(name.into(), sanitize_color(color.into()));
    }

    pub fn get(&self, name: &str) -> Option<Hsla> {
        self.tokens.get(name).copied()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.tokens.keys().map(|name| name.as_ref())
    }
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self::dark()
    }
}
