use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ardia_state::sync_engine::apply_batches::{
    ApplyBatch, batches_from_rest, start_applying, valid_batches,
};
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, CycleResult, ExtractContext, Extraction, Listing, ScopeOptions,
    ScopeState, SyncRecord, SyncScopeArgs, Transport, TransportError, sync_scope,
};
use ardia_state::sync_engine::{Clock, IndexMap, IndexSet, canonical};
use serde_json::{Value, json};

struct Empty;

impl Transport for Empty {
    fn write(&self, _scope: &str, _payload: &str) -> Result<String, TransportError> {
        Ok("zzzzzzzzzzzzzzzzzzzzzzzzzz".into())
    }

    fn read(&self, _scope: &str, _known: &[String]) -> Result<Listing, TransportError> {
        Ok(Listing::default())
    }

    fn remove(&self, _scope: &str, _ids: &[String]) -> Result<(), TransportError> {
        Ok(())
    }
}

struct Refusing {
    local: IndexMap<String, Value>,
}

impl Adapter for Refusing {
    fn prefix(&self) -> &str {
        "kv:"
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        Some(Extraction::of(self.local.clone()))
    }

    fn apply(
        &mut self,
        _visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        false
    }
}

const LAUNCH: &str = "this-launch";
const KEYS: usize = 20;

fn now() -> i64 {
    1_795_000_000_000
}

fn later() -> f64 {
    1_000_000.0
}

fn key(i: usize) -> String {
    format!("kv:{i:02}")
}

fn old(i: usize) -> Value {
    json!({ "n": i, "v": "old" })
}

fn new(i: usize) -> Value {
    json!({ "n": i, "v": "new" })
}

fn remote_changes_waiting() -> (ScopeState, IndexMap<String, Value>) {
    let mut state = ScopeState {
        joined: true,
        ..ScopeState::default()
    };
    let mut local = IndexMap::new();
    for i in 0..KEYS {
        state.put_record(
            &key(i),
            SyncRecord {
                h: "0mwwsalis.0000.REMOTE".into(),
                v: new(i),
                o: ("REMOTE".into(), 1),
            },
        );
        state.put_base(&key(i), canonical(&old(i)));
        local.insert(key(i), old(i));
    }
    state.unapplied = (0..KEYS).map(key).collect();
    (state, local)
}

fn cycle(state: &mut ScopeState, local: &IndexMap<String, Value>, persisted: &Rc<Cell<usize>>) {
    let mut adapters: Vec<Box<dyn Adapter>> = vec![Box::new(Refusing {
        local: local.clone(),
    })];
    let mut clock = Clock::with_now("ME", None, now);
    let count = persisted.clone();
    let options = ScopeOptions {
        persist_applying: Some(Box::new(move |_batch: &ApplyBatch| {
            count.set(count.get() + 1);
            Ok(())
        })),
        launch: LAUNCH.to_owned(),
        monotonic: later,
        ..ScopeOptions::default()
    };
    sync_scope(SyncScopeArgs {
        scope: "app",
        state,
        transport: &Empty,
        adapters: &mut adapters,
        clock: &mut clock,
        device: "ME",
        now: &now,
        options,
    })
    .unwrap();
}

fn held_steps(state: &ScopeState) -> usize {
    state.applying.iter().flatten().map(|b| b.k.len()).sum()
}

#[test]
fn an_adapter_that_keeps_refusing_holds_one_copy_of_its_changes() {
    let (mut state, local) = remote_changes_waiting();
    let persisted = Rc::new(Cell::new(0));
    for _ in 0..50 {
        cycle(&mut state, &local, &persisted);
        assert!(
            held_steps(&state) <= 2 * KEYS,
            "{} batches hold {} steps for {KEYS} keys",
            state.applying.iter().flatten().count(),
            held_steps(&state)
        );
    }
    assert_eq!(
        persisted.get(),
        1,
        "a retry of the same changes reuses the batch already written ahead"
    );
    assert_eq!(
        state.unapplied.len(),
        KEYS,
        "the changes still wait to apply"
    );
}

fn failed_batch(id: i64, launch: &str, keys: &[usize], to: fn(usize) -> Value) -> Value {
    let k: serde_json::Map<String, Value> = keys
        .iter()
        .map(|&i| (key(i), json!([canonical(&old(i)), canonical(&to(i))])))
        .collect();
    json!({ "id": id, "p": "kv:", "l": launch, "at": id, "done": 1.0, "f": 1, "k": k })
}

#[test]
fn a_store_already_holding_repeated_copies_drops_them_on_the_next_cycle() {
    let (mut state, local) = remote_changes_waiting();
    let all: Vec<usize> = (0..KEYS).collect();
    let repeated: Vec<Value> = (0..300)
        .map(|n| failed_batch(now() - 1_000 + n, "an-earlier-launch", &all, new))
        .collect();
    state.applying = Some(valid_batches(Some(&Value::Array(repeated))));
    let persisted = Rc::new(Cell::new(0));
    cycle(&mut state, &local, &persisted);
    assert!(
        held_steps(&state) <= 3 * KEYS,
        "{} steps held",
        held_steps(&state)
    );
}

#[test]
fn start_applying_keeps_every_distinct_step_and_only_drops_repeats() {
    let (mut state, _) = remote_changes_waiting();
    let earlier = "an-earlier-launch";
    let older = failed_batch(10, earlier, &[0, 1, 2], new);
    let other_target = failed_batch(11, earlier, &[1], old);
    let newer = failed_batch(12, earlier, &[0, 1, 2, 3], new);
    let this_launch = failed_batch(13, LAUNCH, &[0, 1], new);
    let newest = failed_batch(14, earlier, &[0], new);
    state.applying = Some(valid_batches(Some(&json!([
        older,
        other_target,
        newer,
        this_launch,
        newest
    ]))));
    let before = state.applying.clone();
    start_applying(
        &mut state,
        now(),
        ardia_state::sync_engine::apply_batches::Launch {
            id: LAUNCH,
            monotonic: later(),
            native_save_ms: 30_000.0,
        },
    );
    let ids: Vec<(i64, Vec<String>)> = state
        .applying
        .iter()
        .flatten()
        .map(|b| (b.id, b.k.keys().cloned().collect()))
        .collect();
    assert_eq!(
        ids,
        vec![
            (10, vec![key(0), key(1), key(2)]),
            (11, vec![key(1)]),
            (12, vec![key(1), key(2), key(3)]),
            (13, vec![key(0), key(1)]),
            (14, vec![key(0)]),
        ]
    );
    let mut rest = serde_json::Map::new();
    ardia_state::sync_engine::apply_batches::rest_with_applying(&state, &mut rest);
    assert_eq!(
        batches_from_rest(&rest, before.as_ref()),
        state.applying,
        "the saved step list reads back as the trimmed batches"
    );
}

#[test]
fn a_new_batch_that_couldnt_be_written_ahead_leaves_older_copies_alone() {
    let (mut state, local) = remote_changes_waiting();
    let first_half: Vec<usize> = (0..KEYS / 2).collect();
    state.applying = Some(valid_batches(Some(&json!([failed_batch(
        now() - 1_000,
        LAUNCH,
        &first_half,
        new
    )]))));
    let mut adapters: Vec<Box<dyn Adapter>> = vec![Box::new(Refusing { local })];
    let mut clock = Clock::with_now("ME", None, now);
    let refused = Rc::new(RefCell::new(0));
    let tries = refused.clone();
    let options = ScopeOptions {
        persist_applying: Some(Box::new(move |_batch: &ApplyBatch| {
            *tries.borrow_mut() += 1;
            Err(TransportError::Failed("the disk is full".into()))
        })),
        launch: LAUNCH.to_owned(),
        monotonic: later,
        ..ScopeOptions::default()
    };
    let _ = sync_scope(SyncScopeArgs {
        scope: "app",
        state: &mut state,
        transport: &Empty,
        adapters: &mut adapters,
        clock: &mut clock,
        device: "ME",
        now: &now,
        options,
    });
    assert_eq!(
        *refused.borrow(),
        1,
        "only the steps not yet journaled are written"
    );
    let batches: Vec<i64> = state.applying.iter().flatten().map(|b| b.id).collect();
    assert_eq!(batches, vec![now() - 1_000]);
    assert_eq!(held_steps(&state), KEYS / 2);
}

struct CountingRefusals {
    local: IndexMap<String, Value>,
    tries: Rc<Cell<usize>>,
    accepts: Rc<Cell<bool>>,
    waits: Rc<Cell<bool>>,
    extracts: Rc<Cell<usize>>,
    edit_from: Rc<Cell<usize>>,
    defers: Rc<RefCell<Vec<String>>>,
}

impl Adapter for CountingRefusals {
    fn prefix(&self) -> &str {
        "kv:"
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        self.extracts.set(self.extracts.get() + 1);
        let mut local = self.local.clone();
        if self.extracts.get() >= self.edit_from.get() {
            local.insert(key(0), json!({ "n": 0, "v": "edited here" }));
        }
        Some(Extraction::of(local))
    }

    fn apply_waits(&self) -> bool {
        self.waits.get()
    }

    fn apply(
        &mut self,
        _visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        for key in self.defers.borrow().iter() {
            records.defer(key);
        }
        self.tries.set(self.tries.get() + 1);
        self.accepts.get()
    }
}

struct Night {
    state: ScopeState,
    local: IndexMap<String, Value>,
    at: Rc<Cell<i64>>,
    tries: Rc<Cell<usize>>,
    written_ahead: Rc<Cell<usize>>,
    accepts: Rc<Cell<bool>>,
    waits: Rc<Cell<bool>>,
    extracts: Rc<Cell<usize>>,
    edit_from: Rc<Cell<usize>>,
    defers: Rc<RefCell<Vec<String>>>,
    last: Option<CycleResult>,
}

impl Night {
    fn new() -> Night {
        let (state, local) = remote_changes_waiting();
        Night {
            state,
            local,
            at: Rc::new(Cell::new(now())),
            tries: Rc::new(Cell::new(0)),
            written_ahead: Rc::new(Cell::new(0)),
            accepts: Rc::new(Cell::new(false)),
            waits: Rc::new(Cell::new(false)),
            extracts: Rc::new(Cell::new(0)),
            edit_from: Rc::new(Cell::new(usize::MAX)),
            defers: Rc::new(RefCell::new(Vec::new())),
            last: None,
        }
    }

    fn cycle_after(&mut self, ms: i64) {
        self.at.set(self.at.get() + ms);
        let mut adapters: Vec<Box<dyn Adapter>> = vec![Box::new(CountingRefusals {
            local: self.local.clone(),
            tries: self.tries.clone(),
            accepts: self.accepts.clone(),
            waits: self.waits.clone(),
            extracts: self.extracts.clone(),
            edit_from: self.edit_from.clone(),
            defers: self.defers.clone(),
        })];
        let mut clock = Clock::with_now("ME", None, now);
        let written = self.written_ahead.clone();
        let options = ScopeOptions {
            persist_applying: Some(Box::new(move |_batch: &ApplyBatch| {
                written.set(written.get() + 1);
                Ok(())
            })),
            launch: LAUNCH.to_owned(),
            monotonic: later,
            ..ScopeOptions::default()
        };
        let at = self.at.clone();
        let scope_now = move || at.get();
        let result = sync_scope(SyncScopeArgs {
            scope: "app",
            state: &mut self.state,
            transport: &Empty,
            adapters: &mut adapters,
            clock: &mut clock,
            device: "ME",
            now: &scope_now,
            options,
        })
        .unwrap();
        self.last = Some(result);
    }
}

const CYCLE_MS: i64 = 30_000;

#[test]
fn an_adapter_that_waits_for_its_native_side_is_neither_tried_nor_journaled_and_applies_once_ready()
{
    let mut night = Night::new();
    night.waits.set(true);
    for _ in 0..240 {
        night.cycle_after(CYCLE_MS);
    }
    assert_eq!(
        night.tries.get(),
        0,
        "a waiting adapter is never asked to apply"
    );
    assert_eq!(
        night.written_ahead.get(),
        0,
        "nothing is written ahead for it"
    );
    assert_eq!(held_steps(&night.state), 0);
    assert_eq!(night.state.unapplied.len(), KEYS, "its changes stay queued");
    night.waits.set(false);
    night.accepts.set(true);
    night.cycle_after(CYCLE_MS);
    assert_eq!(
        night.tries.get(),
        1,
        "waiting isn't counted as failing, so it applies at once"
    );
    assert!(night.state.unapplied.is_empty());
    assert_eq!(
        held_steps(&night.state),
        KEYS,
        "the applied batch waits out the native save"
    );
}

#[test]
fn a_held_batch_that_finally_applies_is_marked_applied_and_reads_back_the_same() {
    let mut night = Night::new();
    for _ in 0..3 {
        night.cycle_after(CYCLE_MS);
    }
    assert_eq!(night.written_ahead.get(), 1);
    night.accepts.set(true);
    night.cycle_after(CYCLE_MS);
    assert!(night.state.unapplied.is_empty());
    let flags = |list: &[ApplyBatch]| -> Vec<(bool, bool)> {
        list.iter()
            .map(|b| (b.ok.is_some(), b.f.is_some()))
            .collect()
    };
    let live = night.state.applying.clone().unwrap_or_default();
    assert_eq!(flags(&live), vec![(true, true)]);
    assert!(
        ardia_state::sync_engine::apply_batches::failed_targets(&night.state, "kv:", LAUNCH)
            .is_none(),
        "an applied batch no longer counts as failed"
    );
    let mut rest = serde_json::Map::new();
    ardia_state::sync_engine::apply_batches::rest_with_applying(&night.state, &mut rest);
    let written: Vec<ApplyBatch> = live
        .iter()
        .map(|b| ApplyBatch {
            ok: None,
            f: Some(1),
            ..b.clone()
        })
        .collect();
    let reread = batches_from_rest(&rest, Some(&written)).unwrap_or_default();
    assert_eq!(
        flags(&reread),
        flags(&live),
        "the saved state reads back as the live one"
    );
}

#[test]
fn a_recovered_step_keeps_the_copy_young_enough_to_stay() {
    let (mut state, _) = remote_changes_waiting();
    let day = 86_400_000;
    let recovered = |id: i64| {
        let mut batch = failed_batch(id, "an-earlier-launch", &[0], new);
        batch["r"] = json!(1);
        batch
    };
    let two_days_old = recovered(now() - 2 * day);
    let an_hour_old = recovered(now() - 3_600_000);
    state.applying = Some(valid_batches(Some(&json!([two_days_old, an_hour_old]))));
    start_applying(
        &mut state,
        now(),
        ardia_state::sync_engine::apply_batches::Launch {
            id: LAUNCH,
            monotonic: later(),
            native_save_ms: 30_000.0,
        },
    );
    let kept: Vec<(i64, usize)> = state
        .applying
        .iter()
        .flatten()
        .map(|b| (b.id, b.k.len()))
        .collect();
    assert_eq!(kept, vec![(now() - 3_600_000, 1)]);
}

#[test]
fn a_profile_that_waits_through_its_first_sync_still_applies_as_joining() {
    let mut night = Night::new();
    night.state.joined = false;
    night.waits.set(true);
    night.cycle_after(CYCLE_MS);
    assert!(night.state.joined, "the cycle marks the scope joined");
    assert_eq!(
        night
            .state
            .apply_as
            .as_ref()
            .and_then(|modes| modes.get("kv:"))
            .map(String::as_str),
        Some("joining"),
        "the mode is settled before the wait, as a first apply would"
    );
}

#[test]
fn a_raced_key_in_a_reused_batch_counts_as_a_race() {
    use ardia_state::sync_engine::apply_batches::{HeldBatch, held_raced};
    use std::collections::HashSet;
    let held = vec![HeldBatch {
        id: 7,
        keys: HashSet::from([key(0), key(1)]),
    }];
    assert!(held_raced(&held, &HashSet::from([key(1)])));
    assert!(!held_raced(&held, &HashSet::from([key(2)])));
    assert!(!held_raced(&[], &HashSet::from([key(0)])));
}

#[test]
fn a_held_batch_with_a_deferred_key_is_not_marked_applied() {
    let mut night = Night::new();
    night.cycle_after(CYCLE_MS);
    night.accepts.set(true);
    night.defers.borrow_mut().push(key(0));
    night.cycle_after(CYCLE_MS);
    let flags: Vec<(bool, bool)> = night
        .state
        .applying
        .iter()
        .flatten()
        .map(|b| (b.ok.is_some(), b.f.is_some()))
        .collect();
    assert_eq!(
        flags,
        vec![(false, true)],
        "a deferred key keeps the batch's partial-apply evidence"
    );
}

#[test]
fn a_waiting_adapter_with_nothing_pending_counts_no_wait() {
    let mut night = Night::new();
    night.waits.set(true);
    night.state.unapplied.clear();
    for i in 0..KEYS {
        night.state.put_base(&key(i), canonical(&new(i)));
    }
    night.local = (0..KEYS).map(|i| (key(i), new(i))).collect();
    night.cycle_after(CYCLE_MS);
    assert!(night.state.unapplied.is_empty());
    assert_eq!(night.last.as_ref().map(|c| c.applies_waited), Some(0));
    night.state.put_record(
        &key(0),
        SyncRecord {
            h: "0mwwsalit.0000.REMOTE".into(),
            v: json!({ "n": 0, "v": "newer" }),
            o: ("REMOTE".into(), 2),
        },
    );
    night.state.unapplied.push(key(0));
    night.cycle_after(CYCLE_MS);
    assert_eq!(night.last.as_ref().map(|c| c.applies_waited), Some(1));
}

#[test]
fn recovered_copies_each_keep_their_own_retention_across_cycles() {
    let (mut state, _) = remote_changes_waiting();
    let hour = 3_600_000;
    let recovered = |id: i64| {
        let mut batch = failed_batch(id, "an-earlier-launch", &[0], new);
        batch["r"] = json!(1);
        batch
    };
    let young = now() - hour;
    state.applying = Some(valid_batches(Some(&json!([
        recovered(now() - 23 * hour),
        recovered(young)
    ]))));
    let launch = ardia_state::sync_engine::apply_batches::Launch {
        id: LAUNCH,
        monotonic: later(),
        native_save_ms: 30_000.0,
    };
    start_applying(&mut state, now(), launch);
    assert_eq!(state.applying.iter().flatten().count(), 2);
    start_applying(&mut state, now() + 2 * hour, launch);
    let kept: Vec<(i64, usize)> = state
        .applying
        .iter()
        .flatten()
        .map(|b| (b.id, b.k.len()))
        .collect();
    assert_eq!(
        kept,
        vec![(young, 1)],
        "the younger copy outlives the older one"
    );
}

#[test]
fn copies_recovery_marks_later_keep_the_youngest_retention() {
    let (mut state, _) = remote_changes_waiting();
    let hour = 3_600_000;
    let copy = |id: i64| failed_batch(id, "an-earlier-launch", &[0], new);
    let young = now() - hour;
    state.applying = Some(valid_batches(Some(&json!([
        copy(now() - 23 * hour),
        copy(now() - 12 * hour),
        copy(young)
    ]))));
    let launch = ardia_state::sync_engine::apply_batches::Launch {
        id: LAUNCH,
        monotonic: later(),
        native_save_ms: 30_000.0,
    };
    start_applying(&mut state, now(), launch);
    let ids: Vec<i64> = state.applying.iter().flatten().map(|b| b.id).collect();
    assert_eq!(
        ids,
        vec![now() - 23 * hour, young],
        "the first and the last copy stay"
    );
    for batch in state.applying.iter_mut().flatten() {
        batch.r = Some(1);
    }
    start_applying(&mut state, now() + 2 * hour, launch);
    let kept: Vec<i64> = state.applying.iter().flatten().map(|b| b.id).collect();
    assert_eq!(
        kept,
        vec![young],
        "once recovered, the step lives as long as its youngest copy"
    );
}

#[test]
fn a_race_on_a_held_key_retires_the_fresh_batch_too() {
    use ardia_state::sync_engine::apply_batches::{HeldBatch, WriteAhead, cancel_raced};
    use std::collections::HashSet;
    let (mut state, _) = remote_changes_waiting();
    state.applying = Some(valid_batches(Some(&json!([
        failed_batch(10, LAUNCH, &[0], new),
        failed_batch(11, LAUNCH, &[5], new)
    ]))));
    let retired = Rc::new(RefCell::new(Vec::new()));
    let seen = retired.clone();
    let mut options = ScopeOptions {
        persist_applying: Some(Box::new(move |batch: &ApplyBatch| {
            seen.borrow_mut().push((batch.id, batch.k.len()));
            Ok(())
        })),
        launch: LAUNCH.to_owned(),
        monotonic: later,
        ..ScopeOptions::default()
    };
    let ahead = WriteAhead {
        batch: Some(11),
        held: vec![HeldBatch {
            id: 10,
            keys: HashSet::from([key(0)]),
        }],
        failed: false,
    };
    assert!(cancel_raced(
        &mut state,
        &ahead,
        &HashSet::from([key(0)]),
        &mut options
    ));
    let ids: Vec<i64> = state.applying.iter().flatten().map(|b| b.id).collect();
    assert_eq!(
        ids,
        vec![10],
        "the fresh batch is dropped, the held one stays"
    );
    assert_eq!(
        *retired.borrow(),
        vec![(11, 0)],
        "and its retirement is written"
    );
    assert!(!cancel_raced(
        &mut state,
        &WriteAhead::none(),
        &HashSet::from([key(0)]),
        &mut options
    ));
}
