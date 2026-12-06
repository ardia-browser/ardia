use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ardia_state::sync_engine::scope::{
    Listing, ScopeOptions, ScopeState, SnapshotFile, SyncFile, SyncRecord, Transport,
    TransportError, compact, ingest_snapshot, mark_applied, parse_sync_file, pull,
    snapshot_payload,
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
        disabled_prefixes: None,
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
        disabled_prefixes: None,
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
fn snapshot_coverage_and_disabled_policy_round_trip_separately() {
    let mut snapshot = snapshot("B", NOW, &[("A", 1)], &[]);
    snapshot.omitted_prefixes = Some(vec!["h:".to_owned()]);
    snapshot.omitted_prefix_sources =
        Some(BTreeMap::from([("h:".to_owned(), vec!["A".to_owned()])]));
    snapshot.disabled_prefixes = Some(vec!["bm:".to_owned()]);
    snapshot.omitted_keys = Some(vec!["h:expired".to_owned()]);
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
    assert_eq!(parsed.omitted_keys, Some(vec!["h:expired".to_owned()]));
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
