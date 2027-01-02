mod pages;
mod world;
mod zap;

use std::collections::HashMap;

use engine::EngineTabId;
use serde_json::{Value, json};
use state::TabId;
use state::boosts::{SiteBoost, ZappedGroup, sanitize_label, sanitize_selector};
use theme::profile_theme::ThemeMode;
use ui::host::boost::BoostSessionView;

const MAX_STATUS_CHARS: usize = 240;

#[derive(Clone, Debug)]
struct TabBoostState {
    applied: bool,
    zap_active: bool,
    zap_intensity: u8,
    zap_gen: u64,
    js_status: Option<String>,
    document: u64,
    syncs: u64,
    world: Option<(EngineTabId, i64)>,
}

impl Default for TabBoostState {
    fn default() -> Self {
        Self {
            applied: false,
            zap_active: false,
            zap_intensity: 1,
            zap_gen: 0,
            js_status: None,
            document: 0,
            syncs: 0,
            world: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct BoostBook {
    tabs: HashMap<TabId, TabBoostState>,
    next_zap_id: u64,
}

impl BoostBook {
    pub(crate) fn session(&self, tab: &TabId) -> BoostSessionView {
        self.tabs
            .get(tab)
            .map_or_else(BoostSessionView::default, |s| BoostSessionView {
                zap_active: s.zap_active,
                zap_intensity: s.zap_intensity.clamp(1, 4),
                js_status: s.js_status.clone(),
            })
    }

    pub(crate) fn keep_tabs(&mut self, open: impl Fn(&TabId) -> bool) {
        self.tabs.retain(|tab, _| open(tab));
    }

    pub(crate) fn has_applied_tabs(&self) -> bool {
        self.tabs.values().any(|s| s.applied)
    }

    fn next_group_id(&mut self, taken: &[ZappedGroup]) -> String {
        loop {
            self.next_zap_id = self.next_zap_id.wrapping_add(1);
            let id = format!("zap-{}", self.next_zap_id);
            if taken.iter().all(|group| group.id != id) {
                return id;
            }
        }
    }

    fn note_document(&mut self, tab: &TabId) -> bool {
        let Some(entry) = self.tabs.get_mut(tab) else {
            return false;
        };
        entry.document = entry.document.wrapping_add(1);
        entry.world = None;
        let had_status = entry.js_status.take().is_some();
        let zapping = std::mem::take(&mut entry.zap_active);
        entry.zap_gen = entry.zap_gen.wrapping_add(u64::from(zapping));
        zapping || had_status
    }

    fn note_removed(&mut self, tab: &TabId, sync: u64) {
        if let Some(entry) = self.tabs.get_mut(tab).filter(|entry| entry.syncs == sync) {
            entry.applied = false;
        }
    }
}

fn answered(reply: Option<&Value>, field: &str) -> Option<bool> {
    reply?.get(field)?.as_bool()
}

pub(crate) fn boost_payload(boost: Option<&SiteBoost>, ui_dark: bool) -> Value {
    let Some(boost) = boost.filter(|b| b.enabled && b.has_changes()) else {
        return json!({ "enabled": false });
    };
    let theme = boost.theme.as_ref().map(|t| {
        let stops: Vec<[f64; 3]> = t
            .look
            .stops
            .iter()
            .map(|s| [s.color.r, s.color.g, s.color.b])
            .collect();
        let mode = match t.mode {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
            ThemeMode::Auto => "auto",
        };
        json!({
            "stops": stops,
            "intensity": t.look.intensity,
            "grain": t.look.grain,
            "mode": mode,
        })
    });
    let zapped: Vec<&str> = boost
        .zapped
        .iter()
        .flat_map(|g| g.selectors.iter().map(String::as_str))
        .collect();
    json!({
        "enabled": true,
        "uiDark": ui_dark,
        "theme": theme,
        "font": boost.font.key(),
        "sizePct": boost.size_pct,
        "textCase": boost.text_case.key(),
        "zappedSelectors": zapped,
        "codeEnabled": boost.code_enabled,
        "css": boost.css,
    })
}

pub(crate) fn parse_zap_reply(value: &Value) -> Option<ZapReply> {
    match value.get("kind")?.as_str()? {
        "zapped" => {
            let selectors: Vec<String> = value
                .get("selectors")?
                .as_array()?
                .iter()
                .filter_map(|v| sanitize_selector(v.as_str()?))
                .collect();
            if selectors.is_empty() {
                return None;
            }
            let label = sanitize_label(value.get("label").and_then(Value::as_str).unwrap_or(""));
            Some(ZapReply::Zapped { selectors, label })
        }
        "intensity" => {
            let level = value.get("level")?.as_u64()?.clamp(1, 4) as u8;
            Some(ZapReply::Intensity(level))
        }
        "undo" => Some(ZapReply::Undo),
        "done" => Some(ZapReply::Done),
        _ => None,
    }
}

pub(crate) fn parse_js_reply(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "No reply from page".to_owned();
    };
    let raw = if value.get("ok").and_then(Value::as_bool) == Some(true) {
        value
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("Executed on page")
            .to_owned()
    } else {
        format!(
            "Error: {}",
            value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("failed")
        )
    };
    raw.chars()
        .filter(|c| !c.is_control())
        .take(MAX_STATUS_CHARS)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ZapReply {
    Zapped {
        selectors: Vec<String>,
        label: String,
    },
    Intensity(u8),
    Undo,
    Done,
}

#[cfg(test)]
mod tests;
