use std::time::Duration;

use engine::EngineTabId;
use serde_json::{Value, json};
use state::boosts::{canonical_origin, offered, sanitize_selector};
use state::{TabId, WindowId};
use ui::host::boost::{BoostCommand, BoostSessionView};
use ui::host_data::HostTopics;

use super::world::call_on;
use super::{answered, boost_payload, parse_js_reply};
use crate::coordinator::AppCoordinator;

const JS_DEADLINE: Duration = Duration::from_secs(2);

pub(super) fn page_script(origin: &str, code: &str) -> String {
    format!(
        "if (location.origin !== {origin}) return post(\"result\", \"null\");\ntry {{\n  const out = new Function({code})();\n  post(\"result\", JSON.stringify({{ ok: true, output: out === undefined ? \"Executed on page\" : String(out).slice(0, 240) }}));\n}} catch (err) {{\n  post(\"result\", JSON.stringify({{ ok: false, error: String((err && err.message) || err).slice(0, 240) }}));\n}}",
        origin = Value::from(origin),
        code = Value::from(code),
    )
}

impl AppCoordinator {
    pub(crate) fn boost_session_of(&self, tab: &TabId) -> BoostSessionView {
        self.bridge.lock().boosts.session(tab)
    }

    pub(crate) fn boost_command(&self, command: BoostCommand) {
        match command {
            BoostCommand::Sync(tab) => self.sync_boost_in_tab(&tab),
            BoostCommand::RunJs { tab, code } => self.run_boost_js(&tab, &code),
            BoostCommand::StartZap { tab, intensity } => self.start_boost_zap(&tab, intensity),
            BoostCommand::SetZapIntensity { tab, intensity } => {
                self.set_boost_zap_intensity(&tab, intensity);
            }
            BoostCommand::StopZap(tab) => self.stop_boost_zap(&tab),
            BoostCommand::GhostPreview { tab, selectors } => {
                let clean: Vec<String> = selectors
                    .iter()
                    .filter_map(|selector| sanitize_selector(selector))
                    .collect();
                self.tell_boosts(&tab, "ghostPreview", &[json!(clean)]);
            }
            BoostCommand::ClearGhostPreview(tab) => {
                self.tell_boosts(&tab, "clearGhostPreview", &[]);
            }
        }
    }

    pub(super) fn tell_boosts(&self, tab: &TabId, op: &str, args: &[Value]) {
        self.in_boost_world(tab, call_on(None, op, args), |_, _, _| {});
    }

    pub(super) fn say_boost_refused(&self, window: WindowId, why: String) {
        let now = state::store::now_ms();
        self.dispatch_quietly(state::Action::PushToast {
            window,
            toast: ui::popovers::toast::toast(why, state::windows::ToastKind::Error, None, now),
        });
    }

    pub(crate) fn boost_document_committed(&self, engine_tab: EngineTabId) {
        let Some(tab) = self.state_tab(engine_tab) else {
            return;
        };
        if self.bridge.lock().boosts.note_document(&tab) {
            self.signal.emit(HostTopics::PAGE);
        }
        self.sync_boost_in_tab(&tab);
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
        let Some(listed) = state.tab(tab.as_str()).filter(|tab| offered(&state, tab)) else {
            return;
        };
        let Some(origin) = canonical_origin(&listed.url).filter(|now| refused_on != Some(now))
        else {
            return;
        };
        let boost = state
            .boosts
            .get(&state.engine_profile(&listed.profile_id), &origin);
        let active = boost.is_some_and(|b| b.enabled && b.has_changes());
        let sync = {
            let mut bridge = self.bridge.lock();
            if active {
                bridge.boosts.tabs.entry(tab.clone()).or_default().applied = true;
            }
            let Some(entry) = bridge.boosts.tabs.get_mut(tab).filter(|s| s.applied) else {
                return;
            };
            entry.syncs = entry.syncs.wrapping_add(1);
            entry.syncs
        };
        let payload = boost_payload(boost, state.app_dark(self.system_dark()));
        let call = call_on(Some(&origin), "apply", &[payload, json!(sync)]);
        let (changed, retry) = (tab.clone(), refused_on.is_none());
        self.in_boost_world(tab, call, move |me, reply, _| {
            if answered(reply.as_ref(), "elsewhere") == Some(true) {
                if retry {
                    me.sync_boost(&changed, Some(&origin));
                }
            } else if answered(reply.as_ref(), "applied") == Some(false) {
                me.bridge.lock().boosts.note_removed(&changed, sync);
            }
        });
    }

    pub(super) fn show_stored_boost(&self, tab: &TabId) {
        self.bridge
            .lock()
            .boosts
            .tabs
            .entry(tab.clone())
            .or_default()
            .applied = true;
        self.sync_boost_in_tab(tab);
    }

    fn run_boost_js(&self, tab: &TabId, code: &str) {
        let state = self.store().snapshot();
        let Some(origin) = state
            .tab(tab.as_str())
            .filter(|tab| offered(&state, tab))
            .and_then(|tab| canonical_origin(&tab.url))
        else {
            return;
        };
        let document = self
            .bridge
            .lock()
            .boosts
            .tabs
            .entry(tab.clone())
            .or_default()
            .document;
        let reply = self.evaluate_page_within(tab, &page_script(&origin, code), JS_DEADLINE);
        let (me, tab) = (self.weak(), tab.clone());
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
}
