use std::collections::HashMap;
use std::time::Duration;

use engine::EngineTabId;
use serde_json::{Value, json};
use state::boosts::{
    BoostEdit, SiteBoost, ZappedGroup, canonical_origin, sanitize_label, sanitize_selector,
};
use state::platform::{PlatformProfile, PrimaryModifier};
use state::{Action, TabId};
use theme::profile_theme::ThemeMode;
use ui::host::boost::{BoostCommand, BoostSessionView};
use ui::host_data::HostTopics;

use crate::coordinator::AppCoordinator;

const RUNTIME_SOURCE: &str = include_str!("../assets/boosts/runtime.js");
const CALL_DEADLINE: Duration = Duration::from_millis(800);
const JS_DEADLINE: Duration = Duration::from_millis(2000);
const MAX_STATUS_CHARS: usize = 240;

#[derive(Clone, Copy, Debug)]
pub(crate) struct BoostKeys {
    pub(crate) secret: u32,
    pub(crate) challenge: u32,
}

impl Default for BoostKeys {
    fn default() -> Self {
        Self::new()
    }
}

impl BoostKeys {
    pub(crate) fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x5EED_CAFEu64, |d| d.as_nanos() as u64);
        let secret = ((seed as u32) ^ ((seed >> 32) as u32)).max(1);
        let challenge = secret.rotate_left(13) ^ 0x9E37_79B9;
        Self { secret, challenge }
    }

    pub(crate) fn answer(self) -> u64 {
        u64::from(self.secret ^ self.challenge) * 65537 + u64::from(self.challenge)
    }
}

#[derive(Clone, Debug)]
struct TabBoostState {
    applied: bool,
    zap_active: bool,
    zap_intensity: u8,
    zap_gen: u64,
    js_status: Option<String>,
    document: u64,
    syncs: u64,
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
        }
    }
}

#[derive(Default)]
pub(crate) struct BoostBook {
    keys: BoostKeys,
    tabs: HashMap<TabId, TabBoostState>,
    next_zap_id: u64,
}

impl BoostBook {
    pub(crate) fn keys(&self) -> BoostKeys {
        self.keys
    }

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

    fn note_removed(&mut self, tab: &TabId, sync: u64) {
        if let Some(entry) = self.tabs.get_mut(tab).filter(|entry| entry.syncs == sync) {
            entry.applied = false;
        }
    }

    fn end_zap(&mut self, tab: &TabId) {
        self.tabs.entry(tab.clone()).or_default().zap_active = false;
    }
}

pub(crate) fn runtime_call(keys: BoostKeys, op: &str, args: &[Value]) -> String {
    let install = RUNTIME_SOURCE.replace("__ARDIA_BOOST_SECRET__", &keys.secret.to_string());
    let args = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
    format!(
        "try {{\n{install}\n}} catch (e) {{}}\nconst b = window[Symbol.for(\"ardia.boosts\")];\nif (!b || typeof b.prove !== \"function\" || b.prove({challenge}) !== {answer}) post(\"result\", \"null\");\nelse Promise.resolve(b.{op}(...{args})).then((v) => post(\"result\", JSON.stringify(v)), () => post(\"result\", \"null\"));",
        challenge = keys.challenge,
        answer = keys.answer(),
    )
}

pub(crate) fn runtime_call_on(keys: BoostKeys, origin: &str, op: &str, args: &[Value]) -> String {
    format!(
        "if (location.origin !== {}) post(\"result\", \"{{\\\"elsewhere\\\":true}}\");\nelse {{\n{}\n}}",
        json!(origin),
        runtime_call(keys, op, args)
    )
}

fn answered_elsewhere(reply: Option<&Value>) -> bool {
    reply
        .and_then(|value| value.get("elsewhere"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn removed(reply: Option<&Value>) -> bool {
    reply
        .and_then(|value| value.get("applied"))
        .and_then(Value::as_bool)
        == Some(false)
}

fn undo_key() -> &'static str {
    match PlatformProfile::current().capabilities.primary_modifier() {
        PrimaryModifier::Command => "meta",
        PrimaryModifier::Control => "ctrl",
    }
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

impl AppCoordinator {
    pub(crate) fn boost_session_of(&self, tab: &TabId) -> BoostSessionView {
        self.bridge.lock().boosts.session(tab)
    }

    pub(crate) fn boost_command(&self, command: BoostCommand) {
        match command {
            BoostCommand::Sync(tab) => self.sync_boost_in_tab(&tab),
            BoostCommand::RunJs { tab, code } => self.run_boost_js(&tab, code),
            BoostCommand::StartZap { tab, intensity } => self.start_boost_zap(&tab, intensity),
            BoostCommand::SetZapIntensity { tab, intensity } => {
                self.set_boost_zap_intensity(&tab, intensity);
            }
            BoostCommand::StopZap(tab) => self.stop_boost_zap(&tab),
            BoostCommand::GhostPreview { tab, selectors } => {
                self.preview_boost_ghost(&tab, selectors);
            }
            BoostCommand::ClearGhostPreview(tab) => self.clear_boost_ghost(&tab),
        }
    }

    pub(crate) fn sync_boost_in_engine_tab(&self, engine_tab: EngineTabId) {
        if let Some(tab) = self.state_tab(engine_tab) {
            let cleared = {
                let mut bridge = self.bridge.lock();
                bridge.boosts.tabs.get_mut(&tab).is_some_and(|s| {
                    s.applied = false;
                    s.document = s.document.wrapping_add(1);
                    let had_status = s.js_status.take().is_some();
                    let was = s.zap_active;
                    if was {
                        s.zap_active = false;
                        s.zap_gen = s.zap_gen.wrapping_add(1);
                    }
                    was || had_status
                })
            };
            if cleared {
                self.signal.emit(HostTopics::PAGE);
            }
            self.sync_boost_in_tab(&tab);
        }
    }

    pub(crate) fn sync_all_open_boosts(&self) {
        let tabs: Vec<TabId> = self.store().snapshot().tabs.keys().cloned().collect();
        for tab in tabs {
            self.sync_boost_in_tab(&tab);
        }
    }

    pub(crate) fn sync_boost_in_tab(&self, tab: &TabId) {
        self.sync_boost(tab, None);
    }

    fn sync_boost(&self, tab: &TabId, refused_on: Option<&str>) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !state::boosts::offered(&state, listed) {
            return;
        }
        let Some(origin) = canonical_origin(&listed.url) else {
            return;
        };
        if refused_on == Some(origin.as_str()) {
            return;
        }
        let engine_profile = state.engine_profile(&listed.profile_id);
        let boost = state.boosts.get(&engine_profile, &listed.url);
        let active = boost.is_some_and(|b| b.enabled && b.has_changes());
        let (keys, sync) = {
            let mut bridge = self.bridge.lock();
            let keys = bridge.boosts.keys();
            if active {
                bridge.boosts.tabs.entry(tab.clone()).or_default().applied = true;
            }
            let Some(entry) = bridge.boosts.tabs.get_mut(tab).filter(|s| s.applied) else {
                return;
            };
            entry.syncs = entry.syncs.wrapping_add(1);
            (keys, entry.syncs)
        };
        let ui_dark = state.app_dark(self.system_dark());
        let payload = boost_payload(boost, ui_dark);
        let call = runtime_call_on(keys, &origin, "apply", &[payload]);
        let reply = self.evaluate_page_within(tab, &call, CALL_DEADLINE);
        let (me, tab, retry) = (self.weak(), tab.clone(), refused_on.is_none());
        self.spawn(async move {
            let reply = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            if answered_elsewhere(reply.as_ref()) {
                if retry {
                    me.sync_boost(&tab, Some(&origin));
                }
            } else if removed(reply.as_ref()) {
                me.bridge.lock().boosts.note_removed(&tab, sync);
            }
        });
    }

    fn run_boost_js(&self, tab: &TabId, code: String) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !state::boosts::offered(&state, listed) {
            return;
        }
        let Some(origin) = canonical_origin(&listed.url) else {
            return;
        };
        let (keys, document) = {
            let mut bridge = self.bridge.lock();
            let document = bridge.boosts.tabs.entry(tab.clone()).or_default().document;
            (bridge.boosts.keys(), document)
        };
        let call = runtime_call_on(keys, &origin, "runJs", &[json!(code)]);
        let reply = self.evaluate_page_within(tab, &call, JS_DEADLINE);
        let me = self.weak();
        let tab = tab.clone();
        telemetry::counts::count("boost_js_ran");
        self.spawn(async move {
            let status = parse_js_reply(reply.await.as_ref());
            let Some(me) = me.upgrade() else {
                return;
            };
            let shown = me
                .bridge
                .lock()
                .boosts
                .tabs
                .get_mut(&tab)
                .filter(|entry| entry.document == document)
                .map(|entry| entry.js_status = Some(status))
                .is_some();
            if shown {
                me.signal.emit(HostTopics::PAGE);
            }
        });
    }

    fn start_boost_zap(&self, tab: &TabId, intensity: u8) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        let Some(origin) =
            canonical_origin(&listed.url).filter(|_| state::boosts::offered(&state, listed))
        else {
            return;
        };
        let level = intensity.clamp(1, 4);
        let generation = {
            let mut bridge = self.bridge.lock();
            let entry = bridge.boosts.tabs.entry(tab.clone()).or_default();
            entry.zap_active = true;
            entry.zap_intensity = level;
            entry.zap_gen = entry.zap_gen.wrapping_add(1);
            entry.zap_gen
        };
        self.signal.emit(HostTopics::PAGE);
        self.pump_boost_zap(tab.clone(), origin, generation, level);
    }

    fn pump_boost_zap(&self, tab: TabId, origin: String, generation: u64, level: u8) {
        let Some(engine_tab) = self.engine_tab(&tab) else {
            self.bridge.lock().boosts.end_zap(&tab);
            self.signal.emit(HostTopics::PAGE);
            return;
        };
        let keys = self.bridge.lock().boosts.keys();
        let call = runtime_call_on(
            keys,
            &origin,
            "startZap",
            &[json!(level), json!(undo_key())],
        );
        let reply = self.evaluate_engine_tab(engine_tab, &call, None);
        let me = self.weak();
        self.spawn(async move {
            let answer = reply.await;
            let Some(me) = me.upgrade() else {
                return;
            };
            let current = me
                .bridge
                .lock()
                .boosts
                .tabs
                .get(&tab)
                .map(|s| (s.zap_gen, s.zap_active, s.zap_intensity));
            if current.is_none_or(|(g, active, _)| g != generation || !active) {
                return;
            }
            let next_level = current.map_or(level, |(_, _, l)| l);
            match answer.as_ref().and_then(parse_zap_reply) {
                Some(ZapReply::Zapped { selectors, label }) => {
                    me.record_boost_zap(&tab, &origin, selectors, label);
                    me.pump_boost_zap(tab, origin, generation, next_level);
                }
                Some(ZapReply::Intensity(next)) => {
                    me.bridge
                        .lock()
                        .boosts
                        .tabs
                        .entry(tab.clone())
                        .or_default()
                        .zap_intensity = next;
                    me.signal.emit(HostTopics::PAGE);
                    me.pump_boost_zap(tab, origin, generation, next);
                }
                Some(ZapReply::Undo) => {
                    me.undo_boost_zap(&tab, &origin);
                    me.pump_boost_zap(tab, origin, generation, next_level);
                }
                Some(ZapReply::Done) | None => {
                    me.bridge.lock().boosts.end_zap(&tab);
                    me.signal.emit(HostTopics::PAGE);
                }
            }
        });
    }

    fn record_boost_zap(
        &self,
        tab: &TabId,
        zapped_on: &str,
        selectors: Vec<String>,
        label: String,
    ) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        let Some(origin) = canonical_origin(&listed.url).filter(|now| now == zapped_on) else {
            return;
        };
        let mut boost = state
            .boosts
            .get(&state.engine_profile(&listed.profile_id), &origin)
            .cloned()
            .unwrap_or_default();
        let id = self.bridge.lock().boosts.next_group_id(&boost.zapped);
        if boost.push_zap(id, label, selectors) {
            boost.enabled = true;
            telemetry::counts::count("boost_zapped");
            self.dispatch_quietly(Action::Boost(BoostEdit {
                profile: listed.profile_id.clone(),
                origin,
                boost: Some(boost),
            }));
        }
    }

    fn undo_boost_zap(&self, tab: &TabId, zapped_on: &str) {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        let Some(origin) = canonical_origin(&listed.url).filter(|now| now == zapped_on) else {
            return;
        };
        let Some(mut boost) = state
            .boosts
            .get(&state.engine_profile(&listed.profile_id), &origin)
            .cloned()
        else {
            return;
        };
        if boost.undo_zap().is_some() {
            self.dispatch_quietly(Action::Boost(BoostEdit {
                profile: listed.profile_id.clone(),
                origin,
                boost: Some(boost),
            }));
        }
    }

    fn set_boost_zap_intensity(&self, tab: &TabId, intensity: u8) {
        let level = intensity.clamp(1, 4);
        let keys = {
            let mut bridge = self.bridge.lock();
            bridge
                .boosts
                .tabs
                .entry(tab.clone())
                .or_default()
                .zap_intensity = level;
            bridge.boosts.keys()
        };
        self.signal.emit(HostTopics::PAGE);
        let call = runtime_call(keys, "setZapIntensity", &[json!(level)]);
        let reply = self.evaluate_page_within(tab, &call, CALL_DEADLINE);
        self.spawn(async move {
            let _ = reply.await;
        });
    }

    fn stop_boost_zap(&self, tab: &TabId) {
        let keys = {
            let mut bridge = self.bridge.lock();
            let entry = bridge.boosts.tabs.entry(tab.clone()).or_default();
            entry.zap_active = false;
            entry.zap_gen = entry.zap_gen.wrapping_add(1);
            bridge.boosts.keys()
        };
        self.signal.emit(HostTopics::PAGE);
        let call = runtime_call(keys, "stopZap", &[]);
        let reply = self.evaluate_page_within(tab, &call, CALL_DEADLINE);
        self.spawn(async move {
            let _ = reply.await;
        });
    }

    fn preview_boost_ghost(&self, tab: &TabId, selectors: Vec<String>) {
        let clean: Vec<String> = selectors
            .iter()
            .filter_map(|s| sanitize_selector(s))
            .collect();
        let keys = self.bridge.lock().boosts.keys();
        let call = runtime_call(keys, "ghostPreview", &[json!(clean)]);
        let reply = self.evaluate_page_within(tab, &call, CALL_DEADLINE);
        self.spawn(async move {
            let _ = reply.await;
        });
    }

    fn clear_boost_ghost(&self, tab: &TabId) {
        let keys = self.bridge.lock().boosts.keys();
        let call = runtime_call(keys, "clearGhostPreview", &[]);
        let reply = self.evaluate_page_within(tab, &call, CALL_DEADLINE);
        self.spawn(async move {
            let _ = reply.await;
        });
    }
}

#[cfg(test)]
mod tests;
