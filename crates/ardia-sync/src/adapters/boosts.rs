use ardia_state::ProfileId;
use ardia_state::actions::Action;
use ardia_state::boosts::{Boost, valid_boost};
use ardia_state::sync_engine::canon::utf16_order;
use ardia_state::sync_engine::canonical;
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use serde_json::Value;

use super::{CycleContext, record_id};

pub const BOOST: &str = "boost:";

pub struct BoostsAdapter {
    cx: CycleContext,
    profile: ProfileId,
}

pub fn adapter(cx: &CycleContext, profile: &ProfileId) -> Box<dyn Adapter> {
    Box::new(BoostsAdapter {
        cx: cx.clone(),
        profile: profile.clone(),
    })
}

pub fn extract_values(boosts: &[Boost]) -> IndexMap<String, Value> {
    boosts
        .iter()
        .map(|boost| (format!("{BOOST}{}", boost.id), boost.without_id()))
        .collect()
}

pub fn merged(
    current: &[Boost],
    visible: &IndexMap<String, Value>,
    changed: &IndexSet<String>,
) -> Option<Vec<Boost>> {
    let mut next = current.to_vec();
    let mut touched = false;
    for key in changed {
        let id = record_id(BOOST, key);
        if id.is_empty() {
            continue;
        }
        let remote = visible.get(key).and_then(|value| valid_boost(id, value));
        let local = next.iter().position(|boost| boost.id == id);
        match (remote, local) {
            (None, Some(at)) if !visible.contains_key(key) => {
                next.remove(at);
                touched = true;
            }
            (Some(remote), None) => {
                next.push(remote);
                touched = true;
            }
            (Some(remote), Some(at))
                if canonical(&next[at].without_id()) != canonical(&remote.without_id()) =>
            {
                next[at] = remote;
                touched = true;
            }
            _ => {}
        }
    }
    touched.then(|| {
        next.sort_by(|a, b| utf16_order(&a.id, &b.id));
        next
    })
}

impl Adapter for BoostsAdapter {
    fn prefix(&self) -> &str {
        BOOST
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.profile_view(&self.profile)?;
        Some(Extraction::of(extract_values(
            state.boosts_of(&self.profile),
        )))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        let Some(state) = self.cx.view.profile_view(&self.profile) else {
            return false;
        };
        let Some(next) = merged(state.boosts_of(&self.profile), visible, changed) else {
            return true;
        };
        self.cx
            .host
            .dispatch(Action::ReplaceBoosts {
                profile: self.profile.clone(),
                boosts: next,
            })
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::data_engine::fake;
    use crate::adapters::tests_support::{MemoryTransport, run_cycle};
    use ardia_state::BrowserState;
    use ardia_state::sync_engine::scope::ScopeState;
    use serde_json::json;
    use std::sync::Arc;

    fn boost(id: &str, domain: &str) -> Boost {
        Boost::blank(id.to_owned(), domain, 5.0)
    }

    fn state_with(boosts: Vec<Boost>) -> BrowserState {
        let mut state = BrowserState::default();
        let key = state.boosts_key(&ProfileId::default_profile());
        Arc::make_mut(&mut state.boosts).set(&key, boosts);
        state
    }

    fn cycle(
        transport: &MemoryTransport,
        scope: &mut ScopeState,
        device: &str,
        cx: &CycleContext,
    ) {
        run_cycle(
            transport,
            "p:x",
            scope,
            device,
            vec![adapter(cx, &ProfileId::default_profile())],
        );
    }

    fn joined() -> ScopeState {
        ScopeState {
            joined: true,
            ..ScopeState::default()
        }
    }

    fn ids(cx: &CycleContext) -> Vec<String> {
        cx.host
            .state()
            .boosts_of(&ProfileId::default_profile())
            .iter()
            .map(|boost| boost.id.clone())
            .collect()
    }

    fn keys(ids: &[&str]) -> IndexSet<String> {
        ids.iter().map(|id| format!("{BOOST}{id}")).collect()
    }

    #[test]
    fn a_record_is_a_boost_without_its_id() {
        let mut shaped = boost("b1", "example.com");
        shaped.zaps = vec![".ad".into()];
        let values = extract_values(&[shaped]);
        assert_eq!(values.keys().collect::<Vec<_>>(), vec!["boost:b1"]);
        let record = &values["boost:b1"];
        assert!(record.get("id").is_none());
        assert_eq!(record["domain"], json!("example.com"));
        assert_eq!(record["zaps"], json!([".ad"]));
        assert_eq!(record["colors"], Value::Null);
        assert_eq!(record["font"], Value::Null);
        assert_eq!(record["textCase"], json!("none"));
        assert_eq!(record["modified"], json!(5));
    }

    #[test]
    fn remote_records_add_replace_and_tombstone_by_id() {
        let local = vec![boost("a", "a.com"), boost("c", "c.com")];
        let remote_b = boost("b", "b.com").without_id();
        let mut edited = boost("c", "c.com");
        edited.subdomains = true;
        let visible: IndexMap<String, Value> = [
            ("boost:b".to_owned(), remote_b),
            ("boost:c".to_owned(), edited.without_id()),
        ]
        .into_iter()
        .collect();
        let next = merged(&local, &visible, &keys(&["b", "c", "a"])).expect("changed");
        assert_eq!(
            next.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "c"]
        );
        assert!(next[1].subdomains);
    }

    #[test]
    fn a_record_that_isnt_a_valid_boost_is_left_alone() {
        let local = vec![boost("a", "a.com")];
        let visible: IndexMap<String, Value> = [
            ("boost:a".to_owned(), json!({ "domain": 3 })),
            ("boost:b".to_owned(), json!({ "domain": "co.uk" })),
            ("boost:".to_owned(), boost("x", "x.com").without_id()),
        ]
        .into_iter()
        .collect();
        assert!(merged(&local, &visible, &keys(&["a", "b", ""])).is_none());
    }

    #[test]
    fn a_same_record_changes_nothing() {
        let local = vec![boost("a", "a.com")];
        let visible: IndexMap<String, Value> =
            [("boost:a".to_owned(), local[0].without_id())].into_iter().collect();
        assert!(merged(&local, &visible, &keys(&["a"])).is_none());
    }

    #[test]
    fn a_boost_made_on_one_mac_appears_on_the_other_and_follows_edits_and_deletes() {
        let transport = MemoryTransport::default();
        let (a, _) = fake::context(state_with(vec![boost("one", "one.com")]), "AAAA");
        let (b, _) = fake::context(state_with(Vec::new()), "BBBB");
        let (mut sa, mut sb) = (joined(), joined());
        cycle(&transport, &mut sa, "AAAA", &a);
        cycle(&transport, &mut sb, "BBBB", &b);
        assert_eq!(ids(&b), vec!["one"]);

        let profile = ProfileId::default_profile();
        let mut edited = boost("one", "one.com");
        edited.zaps = vec![".ad".into()];
        b.host
            .dispatch(Action::ReplaceBoosts {
                profile: profile.clone(),
                boosts: vec![edited],
            })
            .unwrap();
        cycle(&transport, &mut sb, "BBBB", &b);
        cycle(&transport, &mut sa, "AAAA", &a);
        assert_eq!(
            a.host.state().boosts_of(&profile)[0].zaps,
            vec![".ad".to_owned()]
        );

        a.host
            .dispatch(Action::ReplaceBoosts {
                profile,
                boosts: Vec::new(),
            })
            .unwrap();
        cycle(&transport, &mut sa, "AAAA", &a);
        cycle(&transport, &mut sb, "BBBB", &b);
        assert!(ids(&b).is_empty());
    }

    #[test]
    fn a_boost_made_on_each_mac_before_they_meet_ends_up_on_both() {
        let transport = MemoryTransport::default();
        let (a, _) = fake::context(state_with(vec![boost("one", "one.com")]), "AAAA");
        let (b, _) = fake::context(state_with(vec![boost("two", "two.com")]), "BBBB");
        let (mut sa, mut sb) = (joined(), joined());
        cycle(&transport, &mut sa, "AAAA", &a);
        cycle(&transport, &mut sb, "BBBB", &b);
        cycle(&transport, &mut sa, "AAAA", &a);
        assert_eq!(ids(&a), vec!["one", "two"]);
        assert_eq!(ids(&b), vec!["one", "two"]);
    }

    #[test]
    fn a_hostile_record_from_another_device_never_lands() {
        let transport = MemoryTransport::default();
        transport.inject(
            "p:x",
            "EVIL",
            vec![
                ("boost:bad", json!({ "domain": 3 })),
                ("boost:also", json!("text")),
                (
                    "boost:long",
                    json!({
                        "name": "n", "author": "", "domain": "long.com", "subdomains": false,
                        "enabled": true, "colors": null, "font": null, "size": 100,
                        "textCase": "none", "zaps": [], "css": "x".repeat(1024 * 1024 + 1),
                        "js": "", "modified": 1
                    }),
                ),
                (
                    "boost:zapnum",
                    json!({
                        "name": "n", "author": "", "domain": "z.com", "subdomains": false,
                        "enabled": true, "colors": null, "font": null, "size": 100,
                        "textCase": "none", "zaps": [3], "css": "", "js": "", "modified": 1
                    }),
                ),
            ],
        );
        let (a, _) = fake::context(state_with(Vec::new()), "AAAA");
        let mut sa = joined();
        cycle(&transport, &mut sa, "AAAA", &a);
        assert!(ids(&a).is_empty());
    }
}
