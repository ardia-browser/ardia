use std::collections::VecDeque;
use std::sync::{Arc, OnceLock, Weak};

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
    changes: u64,
    everywhere: bool,
    told_everywhere: Option<bool>,
    entries: VecDeque<(ProfileId, String, AutoplaySlot)>,
}

impl AutoplayCache {
    pub(crate) fn clear(&mut self) {
        self.changes += 1;
        self.entries.clear();
    }

    fn change_everywhere(&mut self, everywhere: bool) -> bool {
        self.set_default(everywhere);
        let told = self.told_everywhere.replace(everywhere);
        told.is_some_and(|told| told != everywhere)
    }

    fn set_default(&mut self, everywhere: bool) {
        if self.everywhere != everywhere {
            self.clear();
            self.everywhere = everywhere;
        }
    }

    fn lookup(&mut self, profile: &ProfileId, origin: &str, everywhere: bool) -> AutoplaySlot {
        self.told_everywhere.get_or_insert(everywhere);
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

struct Settled {
    me: Arc<AppCoordinator>,
    decision: AutoplayDecision,
    origin: Option<String>,
    blocked_at_first: bool,
}

async fn settled_autoplay(
    me: Weak<AppCoordinator>,
    tab: &TabId,
    origin: Option<String>,
) -> Option<Settled> {
    let mut first = None;
    loop {
        let (lookup, asked) = {
            let me = me.upgrade()?;
            let lookup = me.autoplay_lookup(tab, origin.as_ref())?;
            (lookup, me.autoplay_question(tab))
        };
        let decision = lookup.await;
        let blocked_at_first = *first.get_or_insert(decision.blocked);
        let me = me.upgrade()?;
        if me.autoplay_question(tab) == asked {
            return Some(Settled {
                me,
                decision,
                origin: asked.1,
                blocked_at_first,
            });
        }
    }
}

impl AppCoordinator {
    fn autoplay_question(&self, tab: &TabId) -> (u64, Option<String>) {
        let state = self.store.snapshot();
        let site = state
            .tab(tab.as_str())
            .map(|listed| url_origin(&listed.url));
        (self.bridge.lock().media.autoplay.changes, site)
    }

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
                let origin = origin.map(String::as_str);
                self.send_page_config(tab, &message.frame_id, origin, false);
            }
            return;
        }
        let me = self.weak();
        let tab = tab.clone();
        let frame = message.frame_id.clone();
        let origin = origin.cloned();
        self.spawn(async move {
            if let Some(settled) = settled_autoplay(me, &tab, origin.clone()).await
                && settled.decision.blocked
            {
                let keep_playing = !settled.blocked_at_first;
                (settled.me).send_page_config(&tab, &frame, origin.as_deref(), keep_playing);
            }
        });
    }

    pub(crate) fn sync_autoplay_everywhere(&self, everywhere: bool) {
        let changed = (self.bridge.lock().media.autoplay).change_everywhere(everywhere);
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
            let me = self.weak();
            self.spawn(async move {
                let Some(settled) = settled_autoplay(me, &tab, None).await else {
                    return;
                };
                let Settled { me, decision, .. } = settled;
                if !decision.blocked && !decision.cacheable {
                    return;
                }
                let Some(engine) = me.engine().filter(|_| me.engine_tab(&tab) == Some(page)) else {
                    return;
                };
                let json =
                    serde_json::json!({ "blocked": decision.blocked, "origin": settled.origin })
                        .to_string();
                if let Err(problem) = engine.call_page(page, "autoplay", &json) {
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

    fn keeps_playing(world: &World) -> Vec<bool> {
        let page = world.engine_tab(&world.front);
        let calls = world.engine.page_calls(page).into_iter();
        calls
            .filter(|(kind, _, _)| kind == "config")
            .map(|(_, _, json)| {
                serde_json::from_str::<Value>(&json).unwrap()["keepPlaying"] == true
            })
            .collect()
    }

    #[test]
    fn a_page_blocked_from_the_start_is_paused_even_when_something_else_changes_meanwhile() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        policy(&world, "block", false);
        let gate = world.engine.gate();
        gate.hold_services(&[GET]);
        hello(&world, "", ORIGIN);
        world.app.invalidate_autoplay();
        while gate.release_all() > 0 {
            world.pump();
            world.app.poll_parked();
        }
        assert_eq!(blocked_frames(&world), [""]);
        assert_eq!(keeps_playing(&world), [false]);
        hello(&world, "child", "https://embedded.example");
        let page = world.engine_tab(&world.front);
        let calls = world.engine.page_calls(page).into_iter();
        let sites: Vec<Value> = calls
            .filter(|(kind, _, _)| kind == "config")
            .map(|(_, _, json)| {
                serde_json::from_str::<Value>(&json).unwrap()["autoplayOrigin"].clone()
            })
            .collect();
        assert_eq!(
            sites,
            [json!(ORIGIN), Value::Null],
            "a frame can't tell which site its tab shows"
        );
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
    fn turning_every_site_off_again_is_news_even_as_the_first_change() {
        let mut cache = AutoplayCache::default();
        assert!(!cache.change_everywhere(false), "no page has asked yet");
        let mut cache = AutoplayCache::default();
        cache.lookup(&ProfileId::new("p"), ORIGIN, true);
        assert!(cache.change_everywhere(false));
        assert!(!cache.change_everywhere(false));
    }

    #[test]
    fn a_failed_lookup_never_lifts_a_block_and_every_answer_names_its_site() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        let settle = || {
            world.pump();
            world.app.poll_parked();
        };
        let tell = || {
            world.app.invalidate_autoplay();
            world.app.tell_open_pages_about_autoplay(None);
            settle();
        };
        policy(&world, "block", false);
        tell();
        world
            .engine
            .set_service_handler(GET, |_, _| Err(EngineError::Cancelled));
        tell();
        assert_eq!(told(&world, &world.front), [true]);
        policy(&world, "allow", false);
        let gate = world.engine.gate();
        gate.hold_services(&[GET]);
        tell();
        let elsewhere = "https://elsewhere.example";
        world.app.dispatch_quietly(Action::UpdatePage {
            tab: world.front.clone(),
            update: ardia_state::PageUpdate {
                url: Some(format!("{elsewhere}/page")),
                ..Default::default()
            },
        });
        while gate.release_all() > 0 {
            settle();
        }
        let page = world.engine_tab(&world.front);
        let calls = world.engine.page_calls(page).into_iter();
        let sites: Vec<Value> = calls
            .filter(|(kind, _, _)| kind == "autoplay")
            .map(|(_, _, json)| serde_json::from_str::<Value>(&json).unwrap()["origin"].clone())
            .collect();
        assert_eq!(sites, [ORIGIN, elsewhere]);
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Set(&'static str),
        AnswerOldest,
        AnswerNewest,
    }

    #[test]
    fn an_open_page_ends_up_with_the_last_choice_in_every_order_of_changes_and_answers() {
        const LENGTH: u32 = 5;
        const STEPS: [Step; 4] = [
            Step::Set("block"),
            Step::Set("allow"),
            Step::AnswerOldest,
            Step::AnswerNewest,
        ];
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        let engine = &world.engine;
        engine.set_service_handler("ac_site_settings_set", |_, _| Ok(json!({})));
        let profile = world.app.store().snapshot().profile_order[0].clone();
        let gate = engine.gate();
        gate.hold_services(&[GET]);
        let settle = || {
            world.pump();
            world.app.poll_parked();
        };
        for number in 0..STEPS.len().pow(LENGTH) {
            let mut rest = number;
            let mut last = None;
            let mut path = Vec::new();
            engine.take_calls();
            for _ in 0..LENGTH {
                let step = STEPS[rest % STEPS.len()];
                rest /= STEPS.len();
                path.push(step);
                let held = gate.held();
                match step {
                    Step::Set(value) => {
                        last = Some(value);
                        policy(&world, value, false);
                        let _saving = world.app.run_settings_call(SettingsCall::SetSiteSetting {
                            profile: profile.clone(),
                            origin: ORIGIN.into(),
                            kind: "autoplay".into(),
                            value: value.into(),
                        });
                    }
                    Step::AnswerOldest => drop(held.first().map(|held| gate.release(held.id))),
                    Step::AnswerNewest => drop(held.last().map(|held| gate.release(held.id))),
                }
                settle();
            }
            while gate.release_all() > 0 {
                settle();
            }
            if let Some(last) = last {
                let heard = told(&world, &world.front);
                assert_eq!(heard.last(), Some(&json!(last == "block")), "{path:?}");
            }
        }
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
        assert_eq!(blocked_frames(&world), ["new", "old", "later"]);
        assert_eq!(
            keeps_playing(&world),
            [false, true, false],
            "a page allowed when it loaded keeps what it started"
        );
    }

    #[test]
    fn failures_and_missing_rules_use_the_default_once_then_retry() {
        let _scope = ControlScope::isolated();
        let world = World::new(0);
        block_everywhere(&world);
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
        assert_eq!(queries(&world).len(), 3);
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
