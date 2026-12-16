use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ardia_state::sync_engine::scope::{
    DisabledPolicy, Listing, OmissionPolicy, ScopeOptions, ScopeState, SnapshotFile, SyncFile,
    SyncRecord, Transport, TransportError, compact, ingest_snapshot, mark_applied, parse_sync_file,
    pull, snapshot_payload,
};
use ardia_state::sync_engine::{Clock, IndexMap, IndexSet, format_hlc};
use serde_json::{Value, json};

const NOW: i64 = 1_790_000_010_000;

fn fixed_now() -> i64 {
    NOW
}

struct Listed(Vec<(String, String)>);

impl Transport for Listed {
    fn write(&self, _scope: &str, _payload: &str) -> Result<String, TransportError> {
        Ok("unused".to_owned())
    }

    fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
        Ok(Listing {
            files: self.0.clone(),
            pending: Vec::new(),
            damaged: Vec::new(),
            present: self.0.iter().map(|(id, _)| id.clone()).collect(),
        })
    }

    fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
        Ok(())
    }
}

fn record(h: String, v: Value, device: &str, seq: u64) -> SyncRecord {
    SyncRecord {
        h,
        v,
        o: (device.to_owned(), seq),
    }
}

fn holding_an_older_concurrent_write() -> ScopeState {
    let mut state = ScopeState::default();
    state.put_record(
        "kv:k",
        record(format_hlc(NOW - 5_000, 0, "C"), json!("vc"), "C", 1),
    );
    mark_applied(&mut state, "C", 1);
    state
}

fn snapshot(
    device: &str,
    at: i64,
    vv: &[(&str, u64)],
    records: &[(&str, SyncRecord)],
) -> SnapshotFile {
    SnapshotFile {
        v: 1,
        kind: "snapshot".to_owned(),
        device: device.to_owned(),
        at,
        vv: vv.iter().map(|(d, s)| ((*d).to_owned(), *s)).collect(),
        seen: BTreeMap::new(),
        omitted_prefixes: None,
        omitted_prefix_sources: None,
        omission_policies: None,
        disabled_prefixes: None,
        disabled_policy: None,
        omitted_keys: None,
        records: records
            .iter()
            .map(|(k, r)| ((*k).to_owned(), r.clone()))
            .collect::<IndexMap<_, _>>(),
    }
}

fn written_by_a() -> SnapshotFile {
    snapshot(
        "A",
        NOW - 3_000,
        &[("A", 1)],
        &[(
            "kv:k",
            record(format_hlc(NOW - 4_000, 0, "A"), json!("v1"), "A", 1),
        )],
    )
}

fn deleted_by_b() -> SnapshotFile {
    snapshot("B", NOW - 2_000, &[("A", 1), ("B", 1)], &[])
}

#[test]
fn a_snapshot_preserves_records_for_omitted_prefixes() {
    let mut state = ScopeState::default();
    state.put_record(
        "bm:kept",
        record(
            format_hlc(NOW - 1_000, 0, "A"),
            json!({"url": "https://example.com"}),
            "A",
            1,
        ),
    );
    let snapshot = SnapshotFile {
        v: 1,
        kind: "snapshot".to_owned(),
        device: "B".to_owned(),
        at: NOW,
        vv: BTreeMap::from([("A".to_owned(), 1)]),
        seen: BTreeMap::new(),
        omitted_prefixes: Some(vec!["bm:".to_owned()]),
        omitted_prefix_sources: None,
        omission_policies: None,
        disabled_prefixes: None,
        disabled_policy: None,
        omitted_keys: None,
        records: IndexMap::new(),
    };
    let mut clock = Clock::with_now("C", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(&mut state, &snapshot, &mut clock, &mut changed, &[]);
    assert!(state.records.contains_key("bm:kept"));
    assert_eq!(state.vv.get("A"), Some(&1));
}

#[test]
fn older_disabled_policy_does_not_win_with_a_larger_version_vector() {
    let newer = SnapshotFile {
        v: 1,
        kind: "snapshot".into(),
        device: "A".into(),
        at: NOW,
        vv: BTreeMap::from([("A".into(), 2)]),
        seen: BTreeMap::new(),
        omitted_prefixes: Some(vec![]),
        omitted_prefix_sources: None,
        omission_policies: None,
        disabled_prefixes: Some(vec![]),
        disabled_policy: Some(DisabledPolicy {
            device: "A".into(),
            at: NOW,
            seq: 2,
            prefixes: vec![],
        }),
        omitted_keys: Some(vec![]),
        records: IndexMap::new(),
    };
    let mut state = ScopeState::default();
    let mut clock = Clock::with_now("B", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(&mut state, &newer, &mut clock, &mut changed, &[]);
    let mut older = newer.clone();
    older.at = NOW - 1;
    older.vv.insert("A".into(), 100);
    older.disabled_prefixes = Some(vec!["bm:".into()]);
    older.disabled_policy = Some(DisabledPolicy {
        device: "A".into(),
        at: NOW - 1,
        seq: 1,
        prefixes: vec!["bm:".into()],
    });
    ingest_snapshot(&mut state, &older, &mut clock, &mut changed, &[]);
    assert_eq!(
        state.disabled_policy.as_ref().unwrap().prefixes,
        Vec::<String>::new()
    );
    let encoded = snapshot_payload(&newer);
    assert!(matches!(
        parse_sync_file(&encoded),
        Some(SyncFile::Snapshot(_))
    ));
}

#[test]
fn snapshot_coverage_and_disabled_policy_round_trip_separately() {
    let mut snapshot = snapshot("B", NOW, &[("A", 1)], &[]);
    snapshot.omitted_prefixes = Some(vec!["h:".to_owned()]);
    snapshot.omitted_prefix_sources =
        Some(BTreeMap::from([("h:".to_owned(), vec!["A".to_owned()])]));
    snapshot.disabled_prefixes = Some(vec!["bm:".to_owned()]);
    snapshot.disabled_policy = Some(DisabledPolicy {
        device: "A".to_owned(),
        at: NOW - 1,
        seq: 2,
        prefixes: vec!["bm:".to_owned()],
    });
    snapshot.omitted_keys = Some(vec!["h:expired".to_owned()]);
    snapshot.omission_policies = Some(BTreeMap::from([(
        "A".to_owned(),
        OmissionPolicy {
            device: "A".to_owned(),
            seq: 2,
            prefixes: vec!["h:".to_owned()],
        },
    )]));
    let parsed = parse_sync_file(&snapshot_payload(&snapshot)).expect("the snapshot parses");
    let SyncFile::Snapshot(parsed) = parsed else {
        panic!("the payload is a snapshot");
    };
    assert_eq!(parsed.omitted_prefixes, Some(vec!["h:".to_owned()]));
    assert_eq!(
        parsed.omitted_prefix_sources,
        Some(BTreeMap::from([("h:".to_owned(), vec!["A".to_owned()])]))
    );
    assert_eq!(parsed.disabled_prefixes, Some(vec!["bm:".to_owned()]));
    assert_eq!(parsed.disabled_policy, snapshot.disabled_policy);
    assert_eq!(parsed.omitted_keys, Some(vec!["h:expired".to_owned()]));
    assert_eq!(parsed.omission_policies, snapshot.omission_policies);
}

#[test]
fn omission_policy_withdrawals_survive_relay_and_reject_stale_claims() {
    struct Capture(RefCell<Vec<String>>);
    impl Transport for Capture {
        fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
            let mut writes = self.0.borrow_mut();
            writes.push(payload.to_owned());
            Ok(format!("snapshot-{}", writes.len()))
        }
        fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
            Ok(Listing::default())
        }
        fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
            Ok(())
        }
    }
    let mut b = ScopeState::default();
    let omitted = SnapshotFile {
        v: 1,
        kind: "snapshot".into(),
        device: "A".into(),
        at: NOW,
        vv: BTreeMap::from([("A".into(), 1)]),
        seen: BTreeMap::new(),
        omitted_prefixes: Some(vec!["bm:".into()]),
        omitted_prefix_sources: Some(BTreeMap::from([("bm:".into(), vec!["A".into()])])),
        omission_policies: Some(BTreeMap::from([(
            "A".into(),
            OmissionPolicy {
                device: "A".into(),
                seq: 2,
                prefixes: vec!["bm:".into()],
            },
        )])),
        disabled_prefixes: None,
        disabled_policy: None,
        omitted_keys: None,
        records: IndexMap::new(),
    };
    let mut clock = Clock::with_now("B", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(&mut b, &omitted, &mut clock, &mut changed, &[]);
    let first = Capture(RefCell::new(Vec::new()));
    let mut options = ScopeOptions::default();
    assert!(compact(&mut b, &first, "s", "B", NOW, &mut options, true).unwrap());
    let SyncFile::Snapshot(relayed) = parse_sync_file(&first.0.borrow()[0]).unwrap() else {
        panic!("a snapshot was written");
    };
    assert_eq!(relayed.omission_policies.as_ref().unwrap()["A"].seq, 2);

    let mut c = ScopeState::default();
    let mut c_clock = Clock::with_now("C", None, fixed_now);
    ingest_snapshot(&mut c, &relayed, &mut c_clock, &mut changed, &[]);
    let mut withdrawn = omitted.clone();
    withdrawn.at += 1;
    withdrawn.vv.insert("A".into(), 2);
    withdrawn.omitted_prefixes = Some(Vec::new());
    withdrawn.omitted_prefix_sources = None;
    withdrawn.omission_policies = Some(BTreeMap::from([(
        "A".into(),
        OmissionPolicy {
            device: "A".into(),
            seq: 3,
            prefixes: Vec::new(),
        },
    )]));
    ingest_snapshot(&mut b, &withdrawn, &mut clock, &mut changed, &[]);
    ingest_snapshot(&mut b, &omitted, &mut clock, &mut changed, &[]);
    let second = Capture(RefCell::new(Vec::new()));
    assert!(compact(&mut b, &second, "s", "B", NOW, &mut options, true).unwrap());
    let SyncFile::Snapshot(latest) = parse_sync_file(&second.0.borrow()[0]).unwrap() else {
        panic!("a snapshot was written");
    };
    assert_eq!(latest.omitted_prefixes, Some(Vec::new()));
    assert_eq!(latest.omission_policies.as_ref().unwrap()["A"].seq, 3);
    ingest_snapshot(&mut c, &latest, &mut c_clock, &mut changed, &[]);
    assert!(c.omitted_prefix_sources.is_empty());
    let restored = ScopeState::from_value(&c.to_value()).expect("the omission policy persists");
    assert_eq!(restored.omission_policies["A"].seq, 3);
}

#[test]
fn per_key_omission_coverage_survives_repeated_compaction_until_replaced() {
    struct Capture(RefCell<Vec<String>>);
    impl Transport for Capture {
        fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
            let mut writes = self.0.borrow_mut();
            writes.push(payload.to_owned());
            Ok(format!("snapshot-{}", writes.len()))
        }
        fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
            Ok(Listing::default())
        }
        fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
            Ok(())
        }
    }
    let mut state = ScopeState::default();
    state.put_record(
        "h:old",
        record(format_hlc(NOW - 1_000, 0, "A"), json!({"vt": [1]}), "A", 1),
    );
    let expired = |_key: &str, _value: &Value, _now: i64| true;
    let mut options = ScopeOptions {
        expired: Some(&expired),
        ..ScopeOptions::default()
    };
    let first = Capture(RefCell::new(Vec::new()));
    assert!(compact(&mut state, &first, "s", "B", NOW, &mut options, true).unwrap());
    let second = Capture(RefCell::new(Vec::new()));
    assert!(compact(&mut state, &second, "s", "B", NOW, &mut options, true).unwrap());
    let SyncFile::Snapshot(latest) = parse_sync_file(&second.0.borrow()[0]).unwrap() else {
        panic!("a snapshot was written");
    };
    assert_eq!(latest.omitted_keys, Some(vec!["h:old".to_owned()]));
    assert!(state.omitted_keys.contains("h:old"));
    let restored = ScopeState::from_value(&state.to_value()).expect("the omitted key persists");
    assert!(restored.omitted_keys.contains("h:old"));
    state.put_record(
        "h:old",
        record(format_hlc(NOW + 1, 0, "C"), json!({"vt": [2]}), "C", 1),
    );
    assert!(!state.omitted_keys.contains("h:old"));
}

#[test]
fn a_legacy_snapshot_preserves_disabled_types_but_declared_coverage_deletes() {
    let mut state = ScopeState::default();
    state.put_record(
        "bm:kept",
        record(format_hlc(NOW - 1_000, 0, "A"), json!("url"), "A", 1),
    );
    let legacy = snapshot("B", NOW, &[("A", 1)], &[]);
    let mut clock = Clock::with_now("C", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(
        &mut state,
        &legacy,
        &mut clock,
        &mut changed,
        &["bm:".to_owned()],
    );
    assert!(state.records.contains_key("bm:kept"));

    let mut covered = legacy;
    covered.omitted_prefixes = Some(Vec::new());
    ingest_snapshot(
        &mut state,
        &covered,
        &mut clock,
        &mut changed,
        &["bm:".to_owned()],
    );
    assert!(!state.records.contains_key("bm:kept"));
}

#[test]
fn a_snapshot_preserves_expired_history_keys_without_preserving_real_deletions() {
    let mut state = ScopeState::default();
    for key in ["h:expired", "h:deleted"] {
        state.put_record(
            key,
            record(format_hlc(NOW - 1_000, 0, "A"), json!(key), "A", 1),
        );
    }
    let mut snapshot = snapshot("B", NOW, &[("A", 1)], &[]);
    snapshot.omitted_prefixes = Some(Vec::new());
    snapshot.disabled_prefixes = Some(Vec::new());
    snapshot.omitted_keys = Some(vec!["h:expired".to_owned()]);
    let mut clock = Clock::with_now("C", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(
        &mut state,
        &snapshot,
        &mut clock,
        &mut changed,
        &["h:".to_owned()],
    );
    assert!(state.records.contains_key("h:expired"));
    assert!(!state.records.contains_key("h:deleted"));
}

struct LimitedTransport {
    writes: Cell<usize>,
}

impl Transport for LimitedTransport {
    fn max_payload_bytes(&self) -> Option<usize> {
        Some(200)
    }

    fn write(&self, _scope: &str, _payload: &str) -> Result<String, TransportError> {
        self.writes.set(self.writes.get() + 1);
        Ok("snapshot".to_owned())
    }

    fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
        Ok(Listing::default())
    }

    fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
        Ok(())
    }
}

#[test]
fn an_oversized_omitted_key_list_keeps_records_and_bases_until_compaction_can_write() {
    let mut state = ScopeState::default();
    for i in 0..20 {
        let key = format!("h:expired-{i:03}");
        state.put_record(
            &key,
            record(format_hlc(NOW - 1_000, 0, "A"), json!("value"), "A", i + 1),
        );
        state.put_base(&key, "\"value\"".to_owned());
    }
    let expired = |key: &str, _value: &Value, _now: i64| key.starts_with("h:");
    let mut options = ScopeOptions {
        expired: Some(&expired),
        ..ScopeOptions::default()
    };
    let transport = LimitedTransport {
        writes: Cell::new(0),
    };
    assert!(!compact(&mut state, &transport, "s", "A", NOW, &mut options, true).unwrap());
    assert_eq!(state.records.len(), 20);
    assert_eq!(state.base.len(), 20);
    assert_eq!(transport.writes.get(), 0);
}

#[test]
fn compaction_rechecks_disabled_type_drop_permission_against_current_devices() {
    let mut state = ScopeState::default();
    state.put_record(
        "bm:kept",
        record(format_hlc(NOW - 1_000, 0, "A"), json!("url"), "A", 1),
    );
    state.put_record(
        "dev:legacy",
        record(
            format_hlc(NOW - 1_000, 0, "legacy"),
            json!({"n": "old"}),
            "legacy",
            1,
        ),
    );
    let allow_omitted = |state: &ScopeState| {
        let devices = state
            .records
            .iter()
            .filter(|(key, record)| key.starts_with("dev:") && !record.v.is_null());
        let mut devices = devices.peekable();
        devices.peek().is_some()
            && devices.all(|(_, record)| {
                record.v.get("snapshotCoverage").and_then(Value::as_u64) == Some(1)
            })
    };
    let mut options = ScopeOptions {
        allow_omitted_prefixes: Some(&allow_omitted),
        omitted_prefixes: vec!["bm:".to_owned()],
        snapshot_omitted_prefixes: vec!["bm:".to_owned()],
        disabled_prefixes: vec!["bm:".to_owned()],
        ..ScopeOptions::default()
    };
    struct CaptureTransport(RefCell<Option<String>>);
    impl Transport for CaptureTransport {
        fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
            *self.0.borrow_mut() = Some(payload.to_owned());
            Ok("snapshot".to_owned())
        }
        fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
            Ok(Listing::default())
        }
        fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
            Ok(())
        }
    }
    let transport = CaptureTransport(RefCell::new(None));
    assert!(compact(&mut state, &transport, "s", "B", NOW, &mut options, true).unwrap());
    let payload = transport.0.borrow();
    let SyncFile::Snapshot(snapshot) = parse_sync_file(payload.as_deref().unwrap()).unwrap() else {
        panic!("a snapshot was written");
    };
    assert!(snapshot.records.contains_key("bm:kept"));
    assert_eq!(snapshot.omitted_prefixes, Some(Vec::new()));
    assert_eq!(snapshot.disabled_prefixes, Some(vec!["bm:".to_owned()]));
}

fn pulled_in(order: &[(&str, &SnapshotFile)]) -> ScopeState {
    let mut state = holding_an_older_concurrent_write();
    let mut clock = Clock::with_now("D", None, fixed_now);
    let listed = Listed(
        order
            .iter()
            .map(|(id, file)| ((*id).to_owned(), snapshot_payload(file)))
            .collect(),
    );
    pull(
        &mut state,
        &listed,
        "s",
        &mut clock,
        NOW,
        &ScopeOptions::default(),
    )
    .expect("pull");
    state
}

#[test]
fn two_snapshots_converge_on_the_same_records_whatever_order_they_are_listed_in() {
    let (a, b) = (written_by_a(), deleted_by_b());
    let forward = pulled_in(&[("sa", &a), ("sb", &b)]);
    let backward = pulled_in(&[("sb", &b), ("sa", &a)]);
    assert_eq!(forward.records, backward.records);
    assert_eq!(forward.vv, backward.vv);
    assert!(
        forward
            .records
            .get("kv:k")
            .is_none_or(|r| r.v != json!("v1")),
        "the deleted write came back: {:?}",
        forward.records.get("kv:k")
    );
}

#[test]
fn a_snapshot_whose_write_is_already_applied_never_brings_it_back_over_a_local_record() {
    let mut state = holding_an_older_concurrent_write();
    let mut clock = Clock::with_now("D", None, fixed_now);
    let mut changed = IndexSet::new();
    ingest_snapshot(&mut state, &deleted_by_b(), &mut clock, &mut changed, &[]);
    ingest_snapshot(&mut state, &written_by_a(), &mut clock, &mut changed, &[]);
    assert_eq!(state.records["kv:k"].v, json!("vc"));
    assert!(!changed.contains("kv:k"));
}

#[test]
fn desktop_compaction_preserves_newer_disabled_policy_metadata() {
    let mut state = ScopeState::default();
    state.disabled_policy = Some(DisabledPolicy {
        device: "B".into(),
        at: NOW + 100,
        seq: 3,
        prefixes: vec!["tabs:".into()],
    });
    state.files.insert(
        "remote".into(),
        ardia_state::sync_engine::scope::FileMeta {
            d: "Z".into(),
            k: ardia_state::sync_engine::scope::FileKind::Snapshot,
            s: None,
            vv: Some(BTreeMap::new()),
            at: NOW - 90 * 86_400_000,
            b: Some(20),
            disabled_policy: Some(DisabledPolicy {
                device: "Z".into(),
                at: NOW + 200,
                seq: 1,
                prefixes: vec!["history:".into()],
            }),
        },
    );
    struct Capture(RefCell<Option<String>>);
    impl Transport for Capture {
        fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
            *self.0.borrow_mut() = Some(payload.to_owned());
            Ok("local".into())
        }
        fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
            Ok(Listing::default())
        }
        fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
            Ok(())
        }
    }
    let transport = Capture(RefCell::new(None));
    let mut options = ScopeOptions::default();
    options.disabled_prefixes = vec!["bm:".into()];
    options.prune_grace = 0;
    compact(&mut state, &transport, "s", "C", NOW, &mut options, true).unwrap();
    let payload: Value = serde_json::from_str(transport.0.borrow().as_deref().unwrap()).unwrap();
    assert_eq!(payload["disabledPolicy"]["device"], "Z");
    assert_eq!(payload["disabledPrefixes"], json!(["history:"]));
}
