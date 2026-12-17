use ardia_state::ProfileId;
use ardia_theme::color::RgbaColor;
use gpui::{AnyElement, FontWeight, Hsla, SharedString, div, prelude::*};

use super::TILE;
use crate::icon_picker::symbols::{SymbolWeight, icon_symbol, symbol};
use crate::primitives::theme_bridge::hsla;
use crate::scale::px;
use crate::window::chrome::Chrome;

const EMOJI_SIZE: f32 = 17.0;
const LETTER_SIZE: f32 = 13.0;
const PAIR_SIZE: f32 = 12.0;
const SYMBOL_SIZE: f32 = 15.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Glyph {
    Emoji(SharedString),
    Symbol(String),
    Letters(SharedString),
}

pub(super) struct Face {
    pub id: ProfileId,
    pub name: SharedString,
    pub glyph: Glyph,
    pub ring: Hsla,
    pub swatch: RgbaColor,
    pub ink: Hsla,
}

impl Face {
    pub fn painted(&self) -> bool {
        matches!(self.glyph, Glyph::Letters(_))
    }

    pub fn glyph(&self, c: &Chrome, size: f32, text: Hsla) -> AnyElement {
        let scale = size / TILE;
        let ink = if self.painted() { self.ink } else { text };
        let line = |label: &SharedString, points: f32| {
            div()
                .text_size(px(points * scale))
                .font_weight(FontWeight::BOLD)
                .text_color(ink)
                .child(label.clone())
                .into_any_element()
        };
        match &self.glyph {
            Glyph::Emoji(emoji) => line(emoji, EMOJI_SIZE),
            Glyph::Letters(letters) if letters.chars().count() > 1 => line(letters, PAIR_SIZE),
            Glyph::Letters(letters) => line(letters, LETTER_SIZE),
            Glyph::Symbol(name) => symbol(
                c.host.as_ref(),
                name,
                SYMBOL_SIZE * scale,
                size,
                SymbolWeight::Semibold,
                ink,
            ),
        }
    }
}

pub(super) fn faces(c: &Chrome, ids: &[ProfileId]) -> Vec<Face> {
    let profiles: Vec<_> = ids.iter().map(|id| c.state.profile(id.as_str())).collect();
    let names: Vec<String> = profiles
        .iter()
        .map(|p| p.map_or_else(String::new, |p| p.name.clone()))
        .collect();
    let letters = initials(&names);
    ids.iter()
        .zip(profiles)
        .zip(names.into_iter().zip(letters))
        .map(|((id, profile), (name, letters))| {
            let swatch = profile
                .map(|p| p.color.preset().spec().swatch)
                .unwrap_or_else(|| c.look.theme.hue());
            let icon = profile.and_then(|p| p.switcher_icon().map(str::to_owned));
            let glyph = match icon {
                Some(icon) => match icon_symbol(Some(&icon)) {
                    Some(name) => Glyph::Symbol(name.to_owned()),
                    None => Glyph::Emoji(SharedString::from(icon)),
                },
                None => Glyph::Letters(SharedString::from(letters)),
            };
            Face {
                id: id.clone(),
                name: SharedString::from(name),
                glyph,
                ring: hsla(swatch),
                swatch,
                ink: hsla(ardia_theme::profile_theme::ink_on(&[swatch], true)),
            }
        })
        .collect()
}

pub(super) fn initials(names: &[String]) -> Vec<String> {
    let first = |name: &str| -> String {
        name.chars()
            .find(|ch| ch.is_alphanumeric())
            .map_or_else(String::new, |ch| ch.to_uppercase().collect())
    };
    let pair = |name: &str| -> String {
        let words: Vec<&str> = name
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        match words.as_slice() {
            [one, two, ..] => format!("{}{}", first(one), first(two)),
            [one] => {
                let mut chars = one.chars();
                let head: String = chars
                    .next()
                    .map(|ch| ch.to_uppercase().collect())
                    .unwrap_or_default();
                let next: String = chars
                    .next()
                    .map(|ch| ch.to_lowercase().collect())
                    .unwrap_or_default();
                format!("{head}{next}")
            }
            [] => String::new(),
        }
    };
    let singles: Vec<String> = names.iter().map(|name| first(name)).collect();
    names
        .iter()
        .zip(&singles)
        .map(|(name, single)| {
            let shared = singles.iter().filter(|other| *other == single).count() > 1;
            if shared { pair(name) } else { single.clone() }
        })
        .collect()
}
