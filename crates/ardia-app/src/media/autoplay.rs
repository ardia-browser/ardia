use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use ardia_engine::{EngineTabId, PageMessage, Services};
use ardia_state::{ProfileId, TabId};
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use serde_json::Value;

use crate::coordinator::AppCoordinator;

fn url_origin(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
        .filter(|o| o != "null")
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
struct AutoplayDecision {
    blocked: bool,
    cacheable: bool,
}

fn autoplay_decision(settings: &Value, everywhere: bool) -> AutoplayDecision {
    let settings = settings
        .get("settings")
        .filter(|inner| inner.is_object())
        .unwrap_or(settings);
    let autoplay = settings.get("autoplay").filter(|entry| entry.is_object());
    let value = autoplay.and_then(|entry| entry.get("value")?.as_str());
    let default = autoplay.and_then(|entry| entry.get("isDefault")?.as_bool());
    AutoplayDecision {
        blocked: value == Some("block") || (everywhere && default.unwrap_or(autoplay.is_none())),
        cacheable: default.is_some()
            && matches!(value, Some("allow" | "block" | "ask" | "default")),
    }
}

const AUTOPLAY_CAPACITY: usize = 64;
type AutoplayLookup = Shared<BoxFuture<'static, AutoplayDecision>>;
type AutoplaySlot = Arc<OnceLock<AutoplayLookup>>;

#[derive(Debug, Default)]
pub(crate) struct AutoplayCache {
    everywhere: bool,
    told_everywhere: Option<bool>,
    entries: VecDeque<(ProfileId, String, AutoplaySlot)>,
}

impl AutoplayCache {
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    fn set_default(&mut self, everywhere: bool) {
        if self.everywhere != everywhere {
            self.clear();
            self.everywhere = everywhere;
        }
    }

    fn lookup(&mut self, profile: &ProfileId, origin: &str, everywhere: bool) -> AutoplaySlot {
        self.set_default(everywhere);
        if let Some(index) = self
            .entries
            .iter()
            .position(|(p, o, _)| p == profile && o == origin)
            && let Some(entry) = self.entries.remove(index)
            && entry
                .2
                .get()
                .and_then(Shared::peek)
                .is_none_or(|d| d.cacheable)
        {
            let slot = entry.2.clone();
            self.entries.push_front(entry);
            return slot;
        }
        let slot = AutoplaySlot::default();
        if origin.len() <= 2048 {
            if self.entries.len() == AUTOPLAY_CAPACITY {
                self.entries.pop_back();
            }
            self.entries
                .push_front((profile.clone(), origin.to_owned(), slot.clone()));
        }
        slot
    }
}

impl AppCoordinator {
    fn autoplay_lookup(&self, tab: &TabId, origin: Option<&String>) -> Option<AutoplayLookup> {
        let state = self.store.snapshot();
        let listed = state.tab(tab.as_str())?;
        let origin = origin.cloned().unwrap_or_else(|| url_origin(&listed.url));
        if !origin.starts_with("http") || self.is_shutting_down() {
            return None;
        }
        let (engine, dir) = (
            self.engine()?,
            self.service_profile_dir(&listed.profile_id)?,
        );
        let everywhere = state.settings.block_autoplay_everywhere;
        let slot =
            self.bridge
                .lock()
                .media
                .autoplay
                .lookup(&listed.profile_id, &origin, everywhere);
        let lookup = slot.get_or_init(|| {
            Services::new(engine.as_ref(), &dir)
                .sites()
                .settings(&origin)
                .map(move |result| {
                    let settings = result.unwrap_or_else(|problem| {
                        log::debug!("autoplay settings didn't load: {problem}");
                        Value::Null
                    });
                    autoplay_decision(&settings, everywhere)
                })
                .boxed()
                .shared()
        });
        Some(lookup.clone())
    }

    pub(super) fn answer_autoplay(&self, tab: &TabId, message: &PageMessage) {
        let origin =
            (message.origin.as_ref()).filter(|origin| message.main_frame && !origin.is_empty());
        let Some(lookup) = self.autoplay_lookup(tab, origin) else {
            return;
        };
        if let Some(decision) = lookup.peek() {
            if decision.blocked {
                self.send_page_config(tab, &message.frame_id);
            }
            return;
        }
        let me = self.weak();
        let tab = tab.clone();
        let frame = message.frame_id.clone();
        self.spawn(async move {
            if lookup.await.blocked
                && let Some(me) = me.upgrade()
            {
                me.send_page_config(&tab, &frame);
            }
        });
    }

    pub(crate) fn sync_autoplay_everywhere(&self, everywhere: bool) {
        let changed = {
            let mut bridge = self.bridge.lock();
            let before = bridge.media.autoplay.told_everywhere.replace(everywhere);
            bridge.media.autoplay.set_default(everywhere);
            before.unwrap_or_default() != everywhere
        };
        if changed {
            self.tell_open_pages_about_autoplay(None);
        }
    }

    pub(crate) fn tell_open_pages_about_autoplay(&self, changed: Option<&str>) {
        let state = self.store.snapshot();
        let open: Vec<(TabId, EngineTabId)> = {
            let bridge = self.bridge.lock();
            let tabs = bridge.tabs.iter();
            tabs.map(|(tab, page)| (tab.clone(), *page)).collect()
        };
        for (tab, page) in open {
            let origin = state
                .tab(tab.as_str())
                .map(|listed| url_origin(&listed.url));
            if changed.is_some_and(|changed| origin.as_deref() != Some(changed)) {
                continue;
            }
            let Some(lookup) = self.autoplay_lookup(&tab, None) else {
                continue;
            };
            let me = self.weak();
            self.spawn(async move {
                let blocked = lookup.await.blocked;
                let told = me.upgrade().and_then(|me| me.engine()).map(|engine| {
                    let json = serde_json::json!({ "blocked": blocked }).to_string();
                    engine.call_page(page, "autoplay", &json)
                });
                if let Some(Err(problem)) = told {
                    log::debug!("{tab} didn't hear about autoplay: {problem}");
                }
            });
        }
    }

    pub(crate) fn invalidate_autoplay(&self) {
        self.bridge.lock().media.autoplay.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::mock::MockCall;
    use ardia_engine::{EngineError, EngineEvent, ServiceEvent};
    use ardia_state::Action;
    use ardia_state::settings::SettingsPatch;
    use ardia_ui::settings::data::SettingsCall;
    use serde_json::json;

    use crate::control_scope::ControlScope;
    use crate::tab_lifecycle::tests::World;

    const GET: &str = "ac_site_settings_get";
    const ORIGIN: &str = "https://front.example";

    fn hello(world: &World, frame: &str, origin: &str) {
        world.engine.emit(EngineEvent::PageMessage {
            tab: world.engine_tab(&world.front),
            message: PageMessage {
                kind: "hello".into(),
                json: "{}".into(),
                frame_id: frame.into(),
                main_frame: frame.is_empty(),
                origin: Some(origin.into()),
            },
        });
        world.pump();
        world.app.poll_parked();
    }

    fn queries(world: &World) -> Vec<Value> {
        world
            .engine
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                MockCall::Service { name, args, .. } if name == GET => Some(args["origin"].clone()),
                _ => None,
            })
            .collect()
    }

    fn blocked_frames(world: &World) -> Vec<String> {
        world
            .engine
            .page_calls(world.engine_tab(&world.front))
            .into_iter()
            .filter(|(kind, _, _)| kind == "config")
            .map(|(_, frame, config)| {
                assert_eq!(
                    serde_json::from_str::<Value>(&config).unwrap()["blockAutoplay"],
                    true
                );
                frame
            })
            .collect()
    }

    fn policy(world: &World, value: &'static str, default: bool) {
        world.engine.set_service_handler(GET, move |_, _| {
            Ok(json!({"settings": {"autoplay": {"value": value, "isDefault": default}}}))
        });
    }

    fn block_everywhere(world: &World) {
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set("blockAutoplayEverywhere", true),
            from_sync: true,
        });
        world.pump();
    }

    #[test]
    fn a_blocked_site_blocks_autoplay_like_the_old_hello_answer() {
        let blocks = |settings: &Value, everywhere| autoplay_decision(settings, everywhere).blocked;
        let blocked =
            json!({ "settings": { "autoplay": { "value": "block", "isDefault": false } } });
        assert!(blocks(&blocked, false));
        let allowed = json!({ "autoplay": { "value": "allow", "isDefault": false } });
        assert!(!blocks(&allowed, true));
        let default = json!({ "autoplay": { "value": "allow", "isDefault": true } });
        assert!(blocks(&default, true));
        assert!(!blocks(&default, false));
        assert!(blocks(&json!(null), true));
        assert!(!blocks(&json!(null), false));
    }

    #[test]
    fn pending_and_completed_hellos_share_only_the_lookup() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        policy(&world, "block", false);
        let gate = world.engine.gate();
        gate.hold_services(&[GET]);
        hello(&world, "", ORIGIN);
        hello(&world, "blank", "about:blank");
        hello(&world, "child", ORIGIN);
        hello(&world, "embedded", "https://other.example");
        assert!(blocked_frames(&world).is_empty());
        assert_eq!(gate.release_all(), 1);
        world.app.poll_parked();
        hello(&world, "late", "");
        assert_eq!(queries(&world), [ORIGIN]);
        assert_eq!(
            blocked_frames(&world),
            ["", "blank", "child", "embedded", "late"]
        );
    }

    #[test]
    fn settings_and_site_data_changes_force_a_fresh_frame_decision() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        let profile = world.app.store().snapshot().profile_order[0].clone();
        policy(&world, "allow", true);
        hello(&world, "initial", ORIGIN);
        hello(&world, "again", ORIGIN);
        assert_eq!(queries(&world), [ORIGIN]);
        block_everywhere(&world);
        hello(&world, "global", ORIGIN);
        assert_eq!(queries(&world).len(), 2);
        policy(&world, "allow", false);
        world
            .engine
            .set_service_handler("ac_site_settings_set", |_, _| Ok(json!({})));
        let mut saved = world.app.run_settings_call(SettingsCall::SetSiteSetting {
            profile: profile.clone(),
            origin: ORIGIN.into(),
            kind: "autoplay".into(),
            value: "allow".into(),
        });
        world.pump();
        assert!(matches!(saved.try_recv(), Ok(Some(Ok(_)))));
        let before = queries(&world).len();
        assert!(
            before > 2,
            "the change looks the site up again for the open page"
        );
        hello(&world, "allowed", ORIGIN);
        assert_eq!(queries(&world).len(), before);
        policy(&world, "block", false);
        let mut cleared = world.app.clear_browsing_data_for(
            profile,
            ardia_ui::ClearBrowsingData {
                history: false,
                site_data: true,
                since: None,
                started_at: 0,
            },
        );
        world.pump();
        world.app.poll_parked();
        assert_eq!(cleared.try_recv(), Ok(Some(true)));
        hello(&world, "cleared", ORIGIN);
        assert_eq!(queries(&world).len(), before + 1);
        assert_eq!(blocked_frames(&world), ["global", "cleared"]);
    }

    fn told(world: &World, tab: &TabId) -> Vec<Value> {
        let page = world.engine_tab(tab);
        let calls = world.engine.page_calls(page).into_iter();
        calls
            .filter(|(kind, _, _)| kind == "autoplay")
            .map(|(_, _, json)| serde_json::from_str::<Value>(&json).unwrap()["blocked"].clone())
            .collect()
    }

    #[test]
    fn an_open_page_hears_when_its_site_or_every_site_is_blocked() {
        let _scope = ControlScope::isolated();
        let world = World::new(1);
        let other = &world.hidden[0];
        let engine = &world.engine;
        engine.set_service_handler("ac_site_settings_set", |_, _| Ok(json!({})));
        policy(&world, "allow", true);
        hello(&world, "", ORIGIN);
        let settle = || {
            world.pump();
            world.app.poll_parked();
        };
        let set = |kind: &str, value: &'static str| {
            policy(&world, value, false);
            let _saving = world.app.run_settings_call(SettingsCall::SetSiteSetting {
                profile: world.app.store().snapshot().profile_order[0].clone(),
                origin: ORIGIN.into(),
                kind: kind.into(),
                value: value.into(),
            });
            settle();
        };
        set("autoplay", "block");
        assert_eq!(told(&world, &world.front), [true]);
        set("sound", "block");
        set("autoplay", "allow");
        assert_eq!(told(&world, &world.front), [true, false]);
        assert_eq!(told(&world, other), Vec::<Value>::new(), "another site");
        policy(&world, "allow", true);
        block_everywhere(&world);
        settle();
        assert_eq!(told(&world, other), [true]);
        assert_eq!(told(&world, &world.front).last(), Some(&json!(true)));
    }

    #[test]
    fn a_late_reply_cannot_restore_the_previous_site_policy() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        policy(&world, "allow", false);
        let gate = world.engine.gate();
        gate.hold_services(&[GET]);
        hello(&world, "old", ORIGIN);
        gate.stop_holding();
        policy(&world, "block", false);
        world.engine.emit(EngineEvent::Service(ServiceEvent {
            topic: "siteSettings.changed".into(),
            profile: None,
            off_the_record: false,
            payload: json!({"type": "autoplay", "origin": ORIGIN}),
        }));
        hello(&world, "new", ORIGIN);
        assert_eq!(gate.release_all(), 1);
        world.app.poll_parked();
        hello(&world, "later", ORIGIN);
        assert_eq!(queries(&world).len(), 2);
        assert_eq!(blocked_frames(&world), ["new", "later"]);
    }

    #[test]
    fn failures_and_missing_rules_use_the_default_once_then_retry() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        block_everywhere(&world);
        assert_eq!(queries(&world).len(), 1, "the open page is told");
        world
            .engine
            .set_service_handler(GET, |_, _| Err(EngineError::Cancelled));
        hello(&world, "failure", ORIGIN);
        world
            .engine
            .set_service_handler(GET, |_, _| Ok(json!({"settings": {}})));
        hello(&world, "missing", ORIGIN);
        policy(&world, "allow", false);
        hello(&world, "recovered", ORIGIN);
        hello(&world, "cached", ORIGIN);
        assert_eq!(queries(&world).len(), 4);
        assert_eq!(blocked_frames(&world), ["failure", "missing"]);
    }

    #[test]
    fn main_frame_origins_stay_separate_and_retire_with_the_profile() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        policy(&world, "block", false);
        hello(&world, "", "https://other.example");
        policy(&world, "allow", false);
        hello(&world, "", "");
        hello(&world, "child", "https://other.example");
        assert_eq!(queries(&world), ["https://other.example", ORIGIN]);
        assert_eq!(blocked_frames(&world), [""]);
        let profile = world.app.store().snapshot().profile_order[0].clone();
        world.app.forget_profile_binding(&profile);
        assert!(world.app.bridge.lock().media.autoplay.entries.is_empty());
    }

    #[test]
    fn the_cache_isolates_profiles_and_origins_and_evicts_the_least_recent() {
        let mut cache = AutoplayCache::default();
        let profile = ProfileId::default_profile();
        let first = cache.lookup(&profile, ORIGIN, false);
        let second = cache.lookup(&ProfileId::from("work"), ORIGIN, false);
        assert!(!Arc::ptr_eq(&first, &second));
        for i in 2..AUTOPLAY_CAPACITY {
            let other = cache.lookup(&profile, &format!("https://site-{i}.example"), false);
            assert!(!Arc::ptr_eq(&first, &other));
        }
        assert!(Arc::ptr_eq(&first, &cache.lookup(&profile, ORIGIN, false)));
        cache.lookup(&profile, "https://extra.example", false);
        assert_eq!(cache.entries.len(), AUTOPLAY_CAPACITY);
        assert!(!Arc::ptr_eq(
            &second,
            &cache.lookup(&ProfileId::from("work"), ORIGIN, false)
        ));
        assert!(Arc::ptr_eq(&first, &cache.lookup(&profile, ORIGIN, false)));
    }
}
