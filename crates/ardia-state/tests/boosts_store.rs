mod common;

use ardia_state::actions::{Action, Topics};
use ardia_state::boosts::{Boost, BoostPatch, document_name};
use ardia_state::ids::ProfileId;
use ardia_state::persistence::DataDir;
use ardia_state::persistence::session::LoadOptions;
use ardia_state::store::BrowserStore;
use std::time::Duration;

fn boost(id: &str, domain: &str) -> Boost {
    Boost::blank(id.into(), domain, 0.0)
}

fn counted(outcome: &ardia_state::actions::Outcome, name: &str) -> u64 {
    outcome
        .counts
        .iter()
        .filter(|(counted, _)| *counted == name)
        .map(|(_, by)| *by)
        .sum()
}

#[test]
fn adding_a_boost_stamps_its_time_notes_the_topic_and_counts_it() {
    let mut w = common::World::new();
    let profile = w.default_profile();
    let out = w.act(Action::AddBoost {
        profile: profile.clone(),
        boost: Box::new(boost("a", "example.com")),
    });
    assert_eq!(counted(&out, "boost_created"), 1);
    assert!(out.changes.topics.contains(Topics::BOOSTS));
    let kept = w.state.boosts_of(&profile);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].modified, w.now as f64);
}

#[test]
fn an_edit_counts_once_and_a_zap_counts_as_a_zap() {
    let mut w = common::World::new();
    let profile = w.default_profile();
    w.act(Action::AddBoost {
        profile: profile.clone(),
        boost: Box::new(boost("a", "example.com")),
    });
    let renamed = w.act(Action::UpdateBoost {
        profile: profile.clone(),
        id: "a".into(),
        patch: Box::new(BoostPatch {
            name: Some("Quiet".into()),
            ..BoostPatch::default()
        }),
    });
    assert_eq!(counted(&renamed, "boost_edited"), 1);
    assert_eq!(counted(&renamed, "boost_zap_used"), 0);
    let zapped = w.act(Action::UpdateBoost {
        profile: profile.clone(),
        id: "a".into(),
        patch: Box::new(BoostPatch {
            zaps: Some(vec![".ad".into()]),
            ..BoostPatch::default()
        }),
    });
    assert_eq!(counted(&zapped, "boost_edited"), 1);
    assert_eq!(counted(&zapped, "boost_zap_used"), 1);
    assert_eq!(w.state.boosts_of(&profile)[0].name, "Quiet");
}

#[test]
fn an_edit_that_changes_nothing_or_misses_counts_nothing() {
    let mut w = common::World::new();
    let profile = w.default_profile();
    w.act(Action::AddBoost {
        profile: profile.clone(),
        boost: Box::new(boost("a", "example.com")),
    });
    let missing = w.act(Action::UpdateBoost {
        profile: profile.clone(),
        id: "ghost".into(),
        patch: Box::new(BoostPatch::enabled(false)),
    });
    assert!(missing.counts.is_empty());
    let gone = w.act(Action::DeleteBoost {
        profile,
        id: "ghost".into(),
    });
    assert!(gone.counts.is_empty());
}

#[test]
fn deleting_and_importing_count_and_a_list_can_be_replaced() {
    let mut w = common::World::new();
    let profile = w.default_profile();
    let imported = w.act(Action::ImportBoost {
        profile: profile.clone(),
        boost: Box::new(boost("a", "example.com")),
    });
    assert_eq!(counted(&imported, "boost_imported"), 1);
    assert_eq!(counted(&imported, "boost_created"), 0);
    let deleted = w.act(Action::DeleteBoost {
        profile: profile.clone(),
        id: "a".into(),
    });
    assert_eq!(counted(&deleted, "boost_deleted"), 1);
    assert!(w.state.boosts_of(&profile).is_empty());
    let replaced = w.act(Action::ReplaceBoosts {
        profile: profile.clone(),
        boosts: vec![boost("x", "a.com"), boost("y", "b.com")],
    });
    assert!(replaced.counts.is_empty());
    assert_eq!(w.state.boosts_of(&profile).len(), 2);
}

#[test]
fn a_private_window_keeps_no_boosts() {
    let mut w = common::World::new();
    let window = w.open();
    let private = ProfileId::incognito(&window, &w.default_profile());
    let out = w.act(Action::AddBoost {
        profile: private,
        boost: Box::new(boost("a", "example.com")),
    });
    assert!(out.counts.is_empty());
    assert!(w.state.boosts.is_empty());
}

#[test]
fn boosts_are_saved_per_profile_reloaded_and_forgotten_with_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    let work = store
        .dispatch(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .unwrap()
        .profile
        .unwrap();
    store
        .dispatch(Action::AddBoost {
            profile: work.clone(),
            boost: Box::new(boost("a", "example.com")),
        })
        .unwrap();
    assert!(store.flush(Duration::from_secs(5)));
    let key = store.snapshot().boosts_key(&work);
    let file = dir.path().join(document_name(&key));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["boosts"][0]["id"], "a");
    drop(store);

    let (again, _) = BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    assert_eq!(again.snapshot().boosts_of(&work).len(), 1);

    again
        .dispatch(Action::DeleteProfile { profile: work })
        .unwrap();
    assert!(again.flush(Duration::from_secs(5)));
    assert!(!file.exists());
}

#[test]
fn a_damaged_or_aside_file_loads_as_nothing_and_never_as_a_profile() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("boosts-p1.json"), b"not json").unwrap();
    std::fs::write(
        dir.path().join("boosts-p1-unreadable-1-2.json"),
        br#"{"version":1,"boosts":[]}"#,
    )
    .unwrap();
    let boosts = ardia_state::boosts::load(&DataDir::new(dir.path()));
    assert!(boosts.of("p1").is_empty());
    assert_eq!(boosts.lists().count(), 1);
}

#[test]
fn bad_entries_in_a_saved_list_are_dropped_and_good_ones_kept() {
    let dir = tempfile::tempdir().unwrap();
    let good = boost("a", "example.com").to_value();
    let doc = serde_json::json!({
        "version": 1,
        "boosts": [good, { "id": "b", "name": 5 }, { "name": "no id" },
            boost("a", "dup.com").to_value()],
    });
    std::fs::write(dir.path().join("boosts-p1.json"), doc.to_string()).unwrap();
    let boosts = ardia_state::boosts::load(&DataDir::new(dir.path()));
    let list = boosts.of("p1");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].domain, "example.com");
}

#[test]
fn duplicating_makes_a_new_boost_with_a_new_id() {
    let original = boost("a", "example.com");
    let copy = original.duplicate(5.0);
    assert_ne!(copy.id, original.id);
    assert_eq!(copy.modified, 5.0);
    assert_eq!(copy.domain, original.domain);
    assert_eq!(copy.css, original.css);
}
