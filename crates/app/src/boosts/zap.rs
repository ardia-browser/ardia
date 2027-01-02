use std::time::Duration;

use serde_json::{Value, json};
use state::boosts::{BoostEdit, BoostRejected, SiteBoost, canonical_origin, offered};
use state::platform::{PlatformProfile, PrimaryModifier};
use state::{Action, TabId};
use ui::host_data::HostTopics;

use super::world::{call_on, installing};
use super::{ZapReply, parse_zap_reply};
use crate::coordinator::AppCoordinator;
use crate::page_world::await_in_world;

const SESSION: Duration = Duration::from_secs(24 * 60 * 60);

fn undo_key() -> &'static str {
    match PlatformProfile::current().capabilities.primary_modifier() {
        PrimaryModifier::Command => "meta",
        PrimaryModifier::Control => "ctrl",
    }
}

#[derive(Clone)]
struct Session {
    tab: TabId,
    origin: String,
    generation: u64,
}

impl AppCoordinator {
    pub(super) fn start_boost_zap(&self, tab: &TabId, intensity: u8) {
        let state = self.store().snapshot();
        let Some(origin) = state
            .tab(tab.as_str())
            .filter(|tab| offered(&state, tab))
            .and_then(|tab| canonical_origin(&tab.url))
        else {
            return;
        };
        let generation = {
            let mut bridge = self.bridge.lock();
            let entry = bridge.boosts.tabs.entry(tab.clone()).or_default();
            entry.zap_active = true;
            entry.zap_intensity = intensity.clamp(1, 4);
            entry.zap_gen = entry.zap_gen.wrapping_add(1);
            entry.zap_gen
        };
        self.signal.emit(HostTopics::PAGE);
        self.pick_next(Session {
            tab: tab.clone(),
            origin,
            generation,
        });
    }

    fn zap_level(&self, session: &Session) -> Option<u8> {
        let bridge = self.bridge.lock();
        let entry = bridge.boosts.tabs.get(&session.tab)?;
        (entry.zap_active && entry.zap_gen == session.generation).then_some(entry.zap_intensity)
    }

    fn pick_next(&self, session: Session) {
        let ready = installing("({ ready: true })");
        let tab = session.tab.clone();
        self.in_boost_world(&tab, ready, move |me, _, world| {
            let Some(level) = me.zap_level(&session) else {
                return;
            };
            let picker = me.engine().zip(me.engine_tab(&session.tab)).zip(world);
            let Some(((engine, engine_tab), world)) = picker else {
                me.finish_boost_zap(&session);
                return;
            };
            let args = [json!(level), json!(undo_key()), json!(session.generation)];
            let call = call_on(Some(&session.origin), "startZap", &args);
            let weak = me.weak();
            me.spawn(async move {
                let reply =
                    await_in_world(engine.as_ref(), engine_tab, world, &call, SESSION).await;
                if let Some(me) = weak.upgrade() {
                    me.take_zap_reply(session, reply.as_ref());
                }
            });
        });
    }

    fn take_zap_reply(&self, session: Session, reply: Option<&Value>) {
        if self.zap_level(&session).is_none() {
            return;
        }
        match reply.and_then(parse_zap_reply) {
            Some(ZapReply::Zapped { selectors, label }) => {
                self.record_boost_zap(&session, selectors, label);
            }
            Some(ZapReply::Intensity(level)) => {
                if let Some(entry) = self.bridge.lock().boosts.tabs.get_mut(&session.tab) {
                    entry.zap_intensity = level;
                }
                self.signal.emit(HostTopics::PAGE);
            }
            Some(ZapReply::Undo) => self.undo_boost_zap(&session),
            Some(ZapReply::Done) | None => return self.finish_boost_zap(&session),
        }
        self.pick_next(session);
    }

    fn finish_boost_zap(&self, session: &Session) {
        if self.zap_level(session).is_some() {
            self.stop_boost_zap(&session.tab);
        }
    }

    fn edit_zapped_boost(
        &self,
        session: &Session,
        edit: impl FnOnce(&mut SiteBoost) -> Result<bool, BoostRejected>,
    ) {
        let state = self.store().snapshot();
        let Some(listed) = state
            .tab(session.tab.as_str())
            .filter(|tab| canonical_origin(&tab.url).as_ref() == Some(&session.origin))
        else {
            return;
        };
        let mut boost = state
            .boosts
            .get(&state.engine_profile(&listed.profile_id), &session.origin)
            .cloned()
            .unwrap_or_default();
        let saved = match edit(&mut boost) {
            Ok(false) => return,
            Ok(true) => self
                .dispatch_action(Action::Boost(BoostEdit {
                    profile: listed.profile_id.clone(),
                    origin: session.origin.clone(),
                    boost: Some(boost),
                }))
                .map(|_| ())
                .map_err(|problem| problem.to_string()),
            Err(refused) => Err(refused.message().to_owned()),
        };
        if let Err(why) = saved {
            self.show_stored_boost(&session.tab);
            self.say_boost_refused(listed.window_id.clone(), why);
        }
    }

    fn record_boost_zap(&self, session: &Session, selectors: Vec<String>, label: String) {
        self.edit_zapped_boost(session, |boost| {
            let id = self.bridge.lock().boosts.next_group_id(&boost.zapped);
            let added = boost.push_zap(id, label, selectors)?;
            if added {
                boost.enabled = true;
                telemetry::counts::count("boost_zapped");
            }
            Ok(added)
        });
    }

    fn undo_boost_zap(&self, session: &Session) {
        self.edit_zapped_boost(session, |boost| Ok(boost.undo_zap().is_some()));
    }

    pub(super) fn set_boost_zap_intensity(&self, tab: &TabId, intensity: u8) {
        let level = intensity.clamp(1, 4);
        self.bridge
            .lock()
            .boosts
            .tabs
            .entry(tab.clone())
            .or_default()
            .zap_intensity = level;
        self.signal.emit(HostTopics::PAGE);
        self.tell_boosts(tab, "setZapIntensity", &[json!(level)]);
    }

    pub(super) fn stop_boost_zap(&self, tab: &TabId) {
        let ended = {
            let mut bridge = self.bridge.lock();
            let Some(entry) = bridge
                .boosts
                .tabs
                .get_mut(tab)
                .filter(|entry| entry.zap_active)
            else {
                return;
            };
            entry.zap_active = false;
            let ended = entry.zap_gen;
            entry.zap_gen = entry.zap_gen.wrapping_add(1);
            ended
        };
        self.signal.emit(HostTopics::PAGE);
        self.tell_boosts(tab, "stopZap", &[json!(ended)]);
    }
}
