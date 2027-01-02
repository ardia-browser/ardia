use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use theme::ProfileTheme;
use url::Url;

use crate::engines::page_engine_of;
use crate::ids::ProfileId;
use crate::json::Fields;
use crate::model::{Millis, PageEngine};
use crate::state::BrowserState;
use crate::tabs::Tab;

pub const DOCUMENT: &str = "boosts.json";
pub const VERSION: u64 = 1;
pub const MIN_SIZE_PCT: u16 = 85;
pub const MAX_SIZE_PCT: u16 = 130;
pub const DEFAULT_SIZE_PCT: u16 = 100;
pub const MAX_ORIGIN_BYTES: usize = 255;
pub const MAX_SELECTOR_BYTES: usize = 512;
pub const MAX_LABEL_CHARS: usize = 80;
pub const MAX_ZAPPED_GROUPS: usize = 64;
pub const MAX_SELECTORS_PER_GROUP: usize = 32;
pub const MAX_CODE_BYTES: usize = 65_536;
pub const MAX_ORIGINS_PER_PROFILE: usize = 512;
pub const MAX_PROFILES: usize = 64;
pub const MAX_STORE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoostFont {
    #[default]
    System,
    Serif,
    Mono,
    Geometric,
    Editorial,
    Playful,
}

impl BoostFont {
    pub const ALL: [Self; 6] = [
        Self::System,
        Self::Serif,
        Self::Mono,
        Self::Geometric,
        Self::Editorial,
        Self::Playful,
    ];

    pub const fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::System => ("system", "System"),
            Self::Serif => ("serif", "Serif"),
            Self::Mono => ("mono", "Mono"),
            Self::Geometric => ("geometric", "Geometric"),
            Self::Editorial => ("editorial", "Editorial"),
            Self::Playful => ("playful", "Playful"),
        }
    }

    pub const fn key(self) -> &'static str {
        self.meta().0
    }

    pub const fn label(self) -> &'static str {
        self.meta().1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoostCase {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl BoostCase {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::Uppercase,
        Self::Lowercase,
        Self::Capitalize,
    ];

    pub const fn meta(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::None => ("none", "Aa", "Normal"),
            Self::Uppercase => ("uppercase", "AA", "Uppercase"),
            Self::Lowercase => ("lowercase", "aa", "Lowercase"),
            Self::Capitalize => ("capitalize", "Ab", "Capitalize"),
        }
    }

    pub const fn key(self) -> &'static str {
        self.meta().0
    }

    pub const fn short(self) -> &'static str {
        self.meta().1
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZappedGroup {
    pub id: String,
    pub label: String,
    pub selectors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteBoost {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ProfileTheme>,
    #[serde(default)]
    pub font: BoostFont,
    #[serde(default = "default_size_pct")]
    pub size_pct: u16,
    #[serde(default)]
    pub text_case: BoostCase,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zapped: Vec<ZappedGroup>,
    #[serde(default = "default_true")]
    pub code_enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub js: String,
    #[serde(default)]
    pub updated_at: Millis,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoostEdit {
    pub profile: ProfileId,
    pub origin: String,
    pub boost: Option<SiteBoost>,
}

const fn default_true() -> bool {
    true
}

const fn default_size_pct() -> u16 {
    DEFAULT_SIZE_PCT
}

impl Default for SiteBoost {
    fn default() -> Self {
        Self {
            enabled: true,
            theme: None,
            font: BoostFont::System,
            size_pct: DEFAULT_SIZE_PCT,
            text_case: BoostCase::None,
            zapped: Vec::new(),
            code_enabled: true,
            css: String::new(),
            js: String::new(),
            updated_at: 0,
        }
    }
}

pub const fn clamp_size_pct(pct: u16) -> u16 {
    if pct < MIN_SIZE_PCT {
        MIN_SIZE_PCT
    } else if pct > MAX_SIZE_PCT {
        MAX_SIZE_PCT
    } else {
        pct
    }
}

pub fn is_allowed_scheme(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

pub fn canonical_origin(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let allowed = is_allowed_scheme(parsed.scheme())
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.host_str().is_some_and(|h| !h.is_empty());
    let origin = allowed.then(|| parsed.origin().ascii_serialization())?;
    let valid = origin != "null"
        && origin.len() <= MAX_ORIGIN_BYTES
        && (origin.starts_with("http://") || origin.starts_with("https://"));
    valid.then_some(origin)
}

pub fn offered(state: &BrowserState, tab: &Tab) -> bool {
    !tab.profile_id.is_incognito()
        && canonical_origin(&tab.url).is_some()
        && page_engine_of(state, tab) == PageEngine::Chromium
}

pub fn toggled(state: &BrowserState, tab: &str) -> Option<BoostEdit> {
    let tab = state.tab(tab).filter(|tab| offered(state, tab))?;
    let origin = canonical_origin(&tab.url)?;
    let mut boost = state
        .boosts
        .get(&state.engine_profile(&tab.profile_id), &origin)
        .filter(|boost| boost.has_changes())?
        .clone();
    boost.enabled = !boost.enabled;
    Some(BoostEdit {
        profile: tab.profile_id.clone(),
        origin,
        boost: Some(boost),
    })
}

pub fn is_safe_selector_bytes(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_SELECTOR_BYTES {
        return false;
    }
    let mut prev = 0u8;
    for &b in bytes {
        if b < 0x20 || b == 0x7f || matches!(b, b'{' | b'}' | b';' | b'<') {
            return false;
        }
        if (prev == b'/' && b == b'*') || (prev == b'*' && b == b'/') {
            return false;
        }
        prev = b;
    }
    true
}

pub fn sanitize_selector(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches([' ', '\t', '\n', '\u{c}', '\r']);
    let ok = is_safe_selector_bytes(trimmed.as_bytes()) && !trimmed.chars().any(char::is_control);
    ok.then(|| trimmed.to_owned())
}

pub fn sanitize_label(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_LABEL_CHARS)
        .collect();
    if clean.is_empty() {
        "Element".to_owned()
    } else {
        clean
    }
}

pub fn sanitize_code(raw: &str) -> String {
    let filtered: String = raw.chars().filter(|&c| c != '\0').collect();
    let mut end = filtered.len().min(MAX_CODE_BYTES);
    while end > 0 && !filtered.is_char_boundary(end) {
        end -= 1;
    }
    filtered[..end].to_owned()
}

fn sanitize_group(group: ZappedGroup) -> Option<ZappedGroup> {
    let mut seen = HashSet::new();
    let selectors: Vec<String> = group
        .selectors
        .into_iter()
        .filter_map(|s| sanitize_selector(&s))
        .filter(|s| seen.insert(s.clone()))
        .take(MAX_SELECTORS_PER_GROUP)
        .collect();
    (!selectors.is_empty()).then(|| ZappedGroup {
        id: sanitize_label(&group.id),
        label: sanitize_label(&group.label),
        selectors,
    })
}

impl SiteBoost {
    pub fn sanitized(mut self) -> Self {
        self.size_pct = clamp_size_pct(self.size_pct);
        self.theme = self
            .theme
            .and_then(|theme| ProfileTheme::sanitize(&theme.to_value()));
        self.css = sanitize_code(&self.css);
        self.js = sanitize_code(&self.js);
        let mut seen = HashSet::new();
        self.zapped = self
            .zapped
            .into_iter()
            .filter_map(sanitize_group)
            .filter(|g| seen.insert(g.id.clone()))
            .take(MAX_ZAPPED_GROUPS)
            .collect();
        self
    }

    pub fn has_changes(&self) -> bool {
        self.theme.is_some()
            || self.font != BoostFont::System
            || self.size_pct != DEFAULT_SIZE_PCT
            || self.text_case != BoostCase::None
            || !self.zapped.is_empty()
            || !self.css.trim().is_empty()
            || !self.js.trim().is_empty()
    }

    pub fn zapped_count(&self) -> usize {
        self.zapped.iter().map(|g| g.selectors.len()).sum()
    }

    pub fn push_zap(
        &mut self,
        id: String,
        label: String,
        selectors: Vec<String>,
    ) -> Result<bool, BoostRejected> {
        let Some(group) = sanitize_group(ZappedGroup {
            id,
            label,
            selectors,
        }) else {
            return Ok(false);
        };
        self.zapped.retain(|existing| existing.id != group.id);
        if self.zapped.len() >= MAX_ZAPPED_GROUPS {
            return Err(BoostRejected::TooManyZaps);
        }
        self.zapped.insert(0, group);
        Ok(true)
    }

    pub fn undo_zap(&mut self) -> Option<ZappedGroup> {
        (!self.zapped.is_empty()).then(|| self.zapped.remove(0))
    }

    pub fn restore_zap(&mut self, id: &str) -> Option<ZappedGroup> {
        let idx = self.zapped.iter().position(|g| g.id == id)?;
        Some(self.zapped.remove(idx))
    }

    pub fn clear_zaps(&mut self) -> bool {
        let had = !self.zapped.is_empty();
        self.zapped.clear();
        had
    }
}

fn entry_payload_bytes(origin: &str, boost: &SiteBoost) -> usize {
    let zapped_bytes: usize = boost
        .zapped
        .iter()
        .map(|g| {
            g.id.len() + g.label.len() + g.selectors.iter().map(String::len).sum::<usize>() + 32
        })
        .sum();
    origin.len() + boost.css.len() + boost.js.len() + zapped_bytes + 512
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoostRejected {
    TooLarge,
    TooManySites,
    TooManyZaps,
}

impl BoostRejected {
    pub const fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "This Boost is too large to save",
            Self::TooManyZaps => {
                "This site has no room for another hidden item. Restore one first."
            }
            Self::TooManySites => "This profile has no room for another Boost. Reset one first.",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoostStore {
    profiles: IndexMap<String, IndexMap<String, SiteBoost>>,
}

impl BoostStore {
    pub fn get(&self, profile: &str, url_or_origin: &str) -> Option<&SiteBoost> {
        self.profiles
            .get(profile)?
            .get(&canonical_origin(url_or_origin)?)
    }

    pub fn of(&self, profile: &str) -> Option<&IndexMap<String, SiteBoost>> {
        self.profiles.get(profile)
    }

    fn payload_bytes(&self) -> usize {
        self.profiles
            .iter()
            .map(|(p, origins)| {
                p.len()
                    + 16
                    + origins
                        .iter()
                        .map(|(o, b)| entry_payload_bytes(o, b))
                        .sum::<usize>()
            })
            .sum()
    }

    pub fn refusal(&self, profile: &str, origin: &str, boost: &SiteBoost) -> Option<BoostRejected> {
        let sites = self.profiles.get(profile);
        let existing = sites.and_then(|sites| sites.get(origin));
        let full = match sites {
            Some(sites) => existing.is_none() && sites.len() >= MAX_ORIGINS_PER_PROFILE,
            None => self.profiles.len() >= MAX_PROFILES,
        };
        if full {
            return Some(BoostRejected::TooManySites);
        }
        let bytes = self
            .payload_bytes()
            .saturating_sub(existing.map_or(0, |b| entry_payload_bytes(origin, b)))
            .saturating_add(if sites.is_none() {
                profile.len() + 16
            } else {
                0
            })
            .saturating_add(entry_payload_bytes(origin, boost));
        (bytes > MAX_STORE_BYTES).then_some(BoostRejected::TooLarge)
    }

    pub fn upsert(
        &mut self,
        profile: &str,
        url_or_origin: &str,
        boost: SiteBoost,
    ) -> Result<bool, BoostRejected> {
        let Some(origin) = canonical_origin(url_or_origin) else {
            return Ok(false);
        };
        if profile.len() > MAX_ORIGIN_BYTES || profile.chars().any(char::is_control) {
            return Ok(false);
        }
        let clean = boost.sanitized();
        if self.profiles.get(profile).and_then(|o| o.get(&origin)) == Some(&clean) {
            return Ok(false);
        }
        if let Some(refused) = self.refusal(profile, &origin, &clean) {
            return Err(refused);
        }
        self.profiles
            .entry(profile.to_owned())
            .or_default()
            .insert(origin, clean);
        Ok(true)
    }

    pub fn remove(&mut self, profile: &str, url_or_origin: &str) -> bool {
        let Some(origin) = canonical_origin(url_or_origin) else {
            return false;
        };
        let Some(origins) = self.profiles.get_mut(profile) else {
            return false;
        };
        let removed = origins.shift_remove(&origin).is_some();
        if origins.is_empty() {
            self.profiles.shift_remove(profile);
        }
        removed
    }

    pub fn forget(&mut self, profile: &str) -> bool {
        self.profiles.shift_remove(profile).is_some()
    }

    pub fn from_value(doc: &Fields) -> Self {
        let mut store = Self::default();
        let profiles = doc
            .get("profiles")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .take(MAX_PROFILES);
        for (profile, raw_origins) in profiles {
            for (origin, raw_boost) in raw_origins
                .as_object()
                .into_iter()
                .flatten()
                .take(MAX_ORIGINS_PER_PROFILE)
            {
                if let Ok(boost) = serde_json::from_value::<SiteBoost>(raw_boost.clone()) {
                    let _ = store.upsert(profile, origin, boost);
                }
            }
        }
        store
    }

    pub fn to_value(&self) -> Value {
        let profiles = self
            .profiles
            .iter()
            .filter_map(|(profile, origins)| {
                let map: Map<String, Value> = origins
                    .iter()
                    .filter_map(|(k, b)| Some((k.clone(), serde_json::to_value(b).ok()?)))
                    .collect();
                (!map.is_empty()).then(|| (profile.clone(), Value::Object(map)))
            })
            .collect();
        serde_json::json!({ "profiles": Value::Object(profiles) })
    }
}

pub fn load_boosts(dir: &crate::persistence::DataDir) -> BoostStore {
    match crate::persistence::documents::read_versioned(dir, DOCUMENT, "version", VERSION) {
        crate::persistence::documents::DocRead::Usable { doc, .. } => BoostStore::from_value(&doc),
        _ => BoostStore::default(),
    }
}

pub fn save_boosts(
    dir: &crate::persistence::DataDir,
    store: &BoostStore,
) -> Result<bool, crate::persistence::PersistError> {
    crate::persistence::documents::write_versioned(
        dir,
        DOCUMENT,
        "version",
        VERSION,
        store.to_value(),
    )
}

#[cfg(test)]
mod tests;
