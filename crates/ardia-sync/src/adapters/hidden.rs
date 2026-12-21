use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use parking_lot::Mutex;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{AdapterMemory, CycleContext, data_engine};
use crate::host::{
    CONTENT_BLOCKER_HIDDEN_FILTERS, CONTENT_BLOCKER_SAVE_HIDDEN_FILTERS, ENGINE_TIMEOUT,
};

pub const HIDDEN: &str = "hid:";
const MAX_RULE_LEN: usize = 1024;
const REVISIONS: &str = "hidden-revisions";

pub fn rule_key(rule: &str) -> String {
    let hash = Sha256::digest(rule.as_bytes());
    let mut key = String::from(HIDDEN);
    for byte in &hash[..16] {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn parse_hiding_rule(filter: &str) -> Option<(&str, &str)> {
    if filter.len() > MAX_RULE_LEN {
        return None;
    }
    let (host, selector) = filter.split_once("##")?;
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
    let selector_ok = !selector.is_empty()
        && !selector.starts_with(['+', '^', ' ', '\t', '\n'])
        && !selector.contains("/*")
        && !selector.chars().any(|c| {
            matches!(c, '{' | '}' | '\u{7f}' | '\u{85}' | '\u{2028}' | '\u{2029}') || c < ' '
        });
    (host_ok && selector_ok).then_some((host, selector))
}

pub fn is_hiding_rule(filter: &str) -> bool {
    parse_hiding_rule(filter).is_some()
}

pub fn hidden_rules(text: &str) -> IndexMap<String, Value> {
    let mut values = IndexMap::new();
    for line in text.lines() {
        let rule = line.trim();
        if is_hiding_rule(rule) {
            values.insert(rule_key(rule), Value::String(rule.to_owned()));
        }
    }
    values
}

pub fn merged_user_filters(text: &str, wanted: &BTreeSet<String>) -> String {
    let mut out = Vec::new();
    let mut placed = BTreeSet::new();
    if !text.is_empty() {
        for line in text.lines() {
            let rule = line.trim();
            if is_hiding_rule(rule) {
                if wanted.contains(rule) && placed.insert(rule.to_owned()) {
                    out.push(rule.to_owned());
                }
            } else {
                out.push(line.to_owned());
            }
        }
    }
    for rule in wanted {
        if !placed.contains(rule) {
            out.push(rule.clone());
        }
    }
    out.join("\n")
}

pub trait HiddenStore: Send + Sync {
    fn read(&self, profile: &ProfileId) -> Option<String>;
    fn save(&self, profile: &ProfileId, expected: &str, text: &str) -> bool;
}

#[derive(Default)]
pub struct HiddenHook(pub Option<Arc<dyn HiddenStore>>);
pub const HOOK: &str = "hidden-store";

#[derive(Default)]
pub struct HiddenRevisions(pub HashMap<ProfileId, u64>);

pub fn note_changed(memory: &Mutex<AdapterMemory>, profile: &ProfileId) {
    let mut memory = memory.lock();
    let revisions = memory.slot::<HiddenRevisions>(REVISIONS);
    *revisions.0.entry(profile.clone()).or_default() += 1;
}

fn revision(cx: &CycleContext, profile: &ProfileId) -> u64 {
    cx.memory
        .lock()
        .slot::<HiddenRevisions>(REVISIONS)
        .0
        .get(profile)
        .copied()
        .unwrap_or(0)
}

pub fn install(cx: &CycleContext, store: Arc<dyn HiddenStore>) {
    cx.memory.lock().slot::<HiddenHook>(HOOK).0 = Some(store);
}

fn hooked(cx: &CycleContext) -> Option<Arc<dyn HiddenStore>> {
    cx.memory.lock().slot::<HiddenHook>(HOOK).0.clone()
}

fn read_user_filters(cx: &CycleContext, profile: &ProfileId) -> Option<String> {
    if let Some(store) = hooked(cx) {
        return store.read(profile);
    }
    cx.host
        .content_blocker_call(
            profile,
            CONTENT_BLOCKER_HIDDEN_FILTERS,
            Value::Null,
            ENGINE_TIMEOUT,
        )
        .and_then(|value| value.as_str().map(str::to_owned))
}

fn save_user_filters(cx: &CycleContext, profile: &ProfileId, expected: &str, text: &str) -> bool {
    if let Some(store) = hooked(cx) {
        return store.save(profile, expected, text);
    }
    cx.host
        .content_blocker_call(
            profile,
            CONTENT_BLOCKER_SAVE_HIDDEN_FILTERS,
            serde_json::json!({ "expected": expected, "text": text }),
            ENGINE_TIMEOUT,
        )
        .is_some_and(|value| value == Value::Bool(true))
}

pub struct HiddenAdapter {
    cx: CycleContext,
    profile: ProfileId,
}

pub fn adapter(cx: &CycleContext, profile: &ProfileId) -> Box<dyn Adapter> {
    Box::new(HiddenAdapter {
        cx: cx.clone(),
        profile: profile.clone(),
    })
}

impl Adapter for HiddenAdapter {
    fn prefix(&self) -> &str {
        HIDDEN
    }

    fn extracts_only_from(&self) -> Option<u64> {
        Some(revision(&self.cx, &self.profile))
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        if !data_engine::profile_open(&self.cx, &self.profile) {
            return None;
        }
        let text = read_user_filters(&self.cx, &self.profile)?;
        Some(Extraction::of(hidden_rules(&text)))
    }

    fn apply_waits(&self) -> bool {
        !data_engine::profile_open(&self.cx, &self.profile)
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        let Some(current) = read_user_filters(&self.cx, &self.profile) else {
            return false;
        };
        let mut wanted = BTreeSet::new();
        for (key, value) in visible {
            let Some(rule) = value.as_str() else {
                continue;
            };
            if rule_key(rule) == *key && is_hiding_rule(rule) {
                wanted.insert(rule.to_owned());
            }
        }
        let next = merged_user_filters(&current, &wanted);
        if next.trim() == current.trim() {
            return true;
        }
        save_user_filters(&self.cx, &self.profile, &current, next.trim())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::adapters::data_engine::fake;
    use crate::adapters::tests_support::{MemoryTransport, run_cycle};
    use ardia_state::sync_engine::scope::ScopeState;
    use parking_lot::Mutex;
    use serde_json::json;

    #[derive(Default)]
    struct FakeStore {
        filters: Mutex<HashMap<ProfileId, String>>,
        refuse_saves: Mutex<usize>,
        reads: Mutex<usize>,
    }

    impl FakeStore {
        fn with(profile: &ProfileId, text: &str) -> Arc<FakeStore> {
            let store = FakeStore::default();
            store
                .filters
                .lock()
                .insert(profile.clone(), text.to_owned());
            Arc::new(store)
        }

        fn text(&self, profile: &ProfileId) -> String {
            self.filters
                .lock()
                .get(profile)
                .cloned()
                .unwrap_or_default()
        }

        fn set(&self, profile: &ProfileId, text: &str) {
            self.filters.lock().insert(profile.clone(), text.to_owned());
        }

        fn reads(&self) -> usize {
            *self.reads.lock()
        }
    }

    impl HiddenStore for FakeStore {
        fn read(&self, profile: &ProfileId) -> Option<String> {
            *self.reads.lock() += 1;
            self.filters.lock().get(profile).cloned()
        }

        fn save(&self, profile: &ProfileId, expected: &str, text: &str) -> bool {
            let mut refuse = self.refuse_saves.lock();
            if *refuse > 0 {
                *refuse -= 1;
                return false;
            }
            let mut filters = self.filters.lock();
            let Some(current) = filters.get(profile) else {
                return false;
            };
            if current.trim() != expected.trim() {
                return false;
            }
            filters.insert(profile.clone(), text.trim().to_owned());
            true
        }
    }

    fn device(store: &Arc<FakeStore>) -> (CycleContext, ScopeState) {
        let (cx, _) = fake::context(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(
                    ardia_state::persistence::session::LoadOptions::default(),
                ),
                1_795_000_000_000,
            ),
            "AAAA",
        );
        install(&cx, store.clone());
        (cx, ScopeState::default())
    }

    fn cycle(transport: &MemoryTransport, cx: &CycleContext, state: &mut ScopeState, device: &str) {
        run_cycle(
            transport,
            "p:test",
            state,
            device,
            vec![adapter(cx, &ProfileId::default_profile())],
        );
    }

    const RULE_A: &str = "x.com##div.r-1bro5k0";
    const RULE_B: &str = "x.com##nav.r-1w6e6rj";
    const GROK: &str = r#"x.com##button[data-testid="GrokDrawerHeader"]"#;

    #[test]
    fn a_rule_hidden_on_one_device_lands_on_the_other_and_removal_travels_back() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let a_store = FakeStore::with(&profile, &format!("{RULE_A}\n"));
        let b_store = FakeStore::with(&profile, "");
        let (a_cx, mut a_state) = device(&a_store);
        let (b_cx, mut b_state) = device(&b_store);

        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        cycle(&transport, &b_cx, &mut b_state, "BBBB");
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        assert_eq!(b_store.text(&profile), RULE_A);

        a_store.set(&profile, "");
        note_changed(&a_cx.memory, &profile);
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        cycle(&transport, &b_cx, &mut b_state, "BBBB");
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        assert_eq!(b_store.text(&profile), "");
    }

    #[test]
    fn devices_merge_their_rules_and_keep_their_own_non_hiding_lines() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let a_store = FakeStore::with(
            &profile,
            &format!("! mine\n||ads.example^\n{RULE_A}\n{RULE_B}\n"),
        );
        let b_store = FakeStore::with(&profile, &format!("{GROK}\n||tracker.example^\n"));
        let (a_cx, mut a_state) = device(&a_store);
        let (b_cx, mut b_state) = device(&b_store);

        for _ in 0..2 {
            cycle(&transport, &a_cx, &mut a_state, "AAAA");
            cycle(&transport, &b_cx, &mut b_state, "BBBB");
        }
        let a = a_store.text(&profile);
        assert!(a.contains(RULE_A) && a.contains(RULE_B) && a.contains(GROK));
        assert!(a.contains("! mine") && a.contains("||ads.example^"));
        assert!(!a.contains("||tracker.example^"));
        let b = b_store.text(&profile);
        assert!(b.contains(RULE_A) && b.contains(RULE_B) && b.contains(GROK));
        assert!(b.contains("||tracker.example^"));
        assert!(!b.contains("! mine") && !b.contains("||ads.example^"));
    }

    #[test]
    fn a_failed_save_is_retried_without_dropping_the_local_rule() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let a_store = FakeStore::with(&profile, &format!("{RULE_A}\n"));
        let b_store = FakeStore::with(&profile, "");
        let (a_cx, mut a_state) = device(&a_store);
        let (b_cx, mut b_state) = device(&b_store);

        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        *b_store.refuse_saves.lock() = 1;
        cycle(&transport, &b_cx, &mut b_state, "BBBB");
        assert_eq!(b_store.text(&profile), "");
        b_store.set(&profile, &format!("{RULE_B}\n"));
        note_changed(&b_cx.memory, &profile);
        cycle(&transport, &b_cx, &mut b_state, "BBBB");
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        cycle(&transport, &b_cx, &mut b_state, "BBBB");
        let b = b_store.text(&profile);
        assert!(b.contains(RULE_A), "{b}");
        assert!(b.contains(RULE_B), "{b}");
    }

    #[test]
    fn an_invalid_or_mismatched_record_is_never_written() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let store = FakeStore::with(&profile, "");
        let (cx, mut state) = device(&store);
        let forged_key = rule_key("x.com##.ok");
        let b_key = rule_key(RULE_B);
        transport.inject(
            "p:test",
            "EVIL",
            vec![
                (forged_key.as_str(), json!("x.com##{oops}")),
                ("hid:0000", json!(RULE_A)),
                (b_key.as_str(), json!(42)),
            ],
        );
        cycle(&transport, &cx, &mut state, "AAAA");
        assert_eq!(store.text(&profile), "");
    }

    #[test]
    fn unchanged_filters_are_not_read_again_until_a_change_is_noted() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let store = FakeStore::with(&profile, &format!("{RULE_A}\n"));
        let (cx, mut state) = device(&store);
        for _ in 0..3 {
            cycle(&transport, &cx, &mut state, "AAAA");
        }
        let settled = store.reads();
        for _ in 0..3 {
            cycle(&transport, &cx, &mut state, "AAAA");
        }
        assert_eq!(store.reads(), settled);

        store.set(&profile, &format!("{RULE_A}\n{RULE_B}\n"));
        note_changed(&cx.memory, &profile);
        cycle(&transport, &cx, &mut state, "AAAA");
        assert!(store.reads() > settled);
        assert!(
            transport
                .all_ops()
                .iter()
                .any(|(key, value)| key == &rule_key(RULE_B) && value == &json!(RULE_B))
        );
    }

    #[test]
    fn an_unreadable_blocker_publishes_nothing() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let a_store = FakeStore::with(&profile, &format!("{RULE_A}\n"));
        let (a_cx, mut a_state) = device(&a_store);
        let (b_cx, mut b_state) = device(&FakeStore::with(&profile, ""));
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        cycle(&transport, &b_cx, &mut b_state, "BBBB");

        struct Closed;
        impl HiddenStore for Closed {
            fn read(&self, _: &ProfileId) -> Option<String> {
                None
            }
            fn save(&self, _: &ProfileId, _: &str, _: &str) -> bool {
                false
            }
        }
        install(&a_cx, Arc::new(Closed));
        note_changed(&a_cx.memory, &profile);
        cycle(&transport, &a_cx, &mut a_state, "AAAA");
        let ops = transport.all_ops();
        assert!(
            ops.iter()
                .any(|(key, value)| key == &rule_key(RULE_A) && value == &json!(RULE_A))
        );
    }

    #[test]
    fn the_hiding_rule_grammar_matches_the_ui_parser() {
        assert!(is_hiding_rule(RULE_A));
        assert!(is_hiding_rule(GROK));
        assert!(is_hiding_rule("sub.example.com##.banner > div"));
        for bad in [
            "",
            "example.com",
            "example.com##",
            "example.com##+js(foo)",
            "example.com##{x}",
            "Example.com##.ad",
            "example.com##.ad\nnext",
            "example.com##.ad /* x */",
            "example.com## .ad",
        ] {
            assert!(!is_hiding_rule(bad), "{bad:?}");
        }
    }
}
