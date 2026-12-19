use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, CycleResult, ExtractContext, Extraction, Listing, MOST_HELD_SEQS,
    ScopeOptions, ScopeState, SyncScopeArgs, Transport, TransportError, pull, sync_scope,
};
use ardia_state::sync_engine::{Clock, IndexMap, IndexSet, format_hlc, hlc_wall};
use serde_json::{Value, json};

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

fn fixed_now() -> i64 {
    1_790_000_010_000
}

struct Folder {
    files: RefCell<IndexMap<String, String>>,
    served: RefCell<u64>,
    budget: Option<usize>,
}

impl Folder {
    fn with(payloads: &[String]) -> Folder {
        Folder {
            files: RefCell::new(
                payloads
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (format!("{:z<26}", format!("file{i}")), p.clone()))
                    .collect(),
            ),
            served: RefCell::new(0),
            budget: None,
        }
    }

    fn with_budget(payloads: &[String], budget: usize) -> Folder {
        Folder {
            budget: Some(budget),
            ..Folder::with(payloads)
        }
    }
}

impl Transport for Folder {
    fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
        let id = format!("{:y<26}", format!("w{}", self.files.borrow().len()));
        self.files
            .borrow_mut()
            .insert(id.clone(), payload.to_owned());
        Ok(id)
    }

    fn read(&self, _scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        let known: HashSet<&String> = known.iter().collect();
        let files = self.files.borrow();
        let mut left = self.budget.unwrap_or(usize::MAX);
        let mut unknown: Vec<(String, String)> = Vec::new();
        let mut pending: Vec<String> = Vec::new();
        for (id, payload) in files.iter().filter(|(id, _)| !known.contains(id)) {
            if payload.len() > left {
                pending.push(id.clone());
                continue;
            }
            left -= payload.len();
            unknown.push((id.clone(), payload.clone()));
        }
        *self.served.borrow_mut() += unknown.len() as u64;
        Ok(Listing {
            files: unknown,
            pending,
            damaged: Vec::new(),
            present: files.keys().cloned().collect(),
        })
    }

    fn remove(&self, _scope: &str, ids: &[String]) -> Result<(), TransportError> {
        let mut files = self.files.borrow_mut();
        for id in ids {
            files.shift_remove(id);
        }
        Ok(())
    }
}

struct Kv {
    local: IndexMap<String, Value>,
}

impl Adapter for Kv {
    fn prefix(&self) -> &str {
        "kv:"
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        Some(Extraction::of(self.local.clone()))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        self.local = visible.clone();
        true
    }
}

fn corpus() -> Vec<String> {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/security/hostile-inputs.mjs");
    let script =
        std::fs::canonicalize(&script).expect("the shared hostile corpus is in the repository");
    let program = "const { pathToFileURL } = await import('node:url'); \
        const corpus = await import(pathToFileURL(process.argv[1]).href); \
        process.stdout.write(JSON.stringify(corpus.HOSTILE_STRINGS.map((entry) => [...Buffer.from(String(entry.value), 'utf8')])));";
    let output = Command::new("node")
        .args(["--input-type=module", "-e", program])
        .arg(&script)
        .output()
        .expect("node reads the shared hostile corpus");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes: Vec<Vec<u8>> = serde_json::from_slice(&output.stdout).expect("json");
    bytes
        .into_iter()
        .map(|value| String::from_utf8_lossy(&value).into_owned())
        .collect()
}

fn hostile_stamps() -> Vec<String> {
    let mut stamps = corpus();
    stamps.extend(
        [
            "",
            ".",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz.0000.EVIL",
            "ZZZZZZZZZ.0000.EVIL",
            "0mwwsalis.000.EVIL",
            "0mwwsalis.0000000000000.EVIL",
            "-mwwsalis.0000.EVIL",
            " mwwsalis.0000.EVIL",
            "0mwwsalis.0000",
            "0mwwsalis.0000\u{0}.EVIL",
            "٣mwwsalis.0000.EVIL",
        ]
        .map(str::to_owned),
    );
    stamps
}

fn log(device: &str, seq: u64, ops: &[(&str, &str)]) -> String {
    json!({
        "v": 1,
        "kind": "log",
        "device": device,
        "seq": seq,
        "at": fixed_now(),
        "ops": ops.iter().map(|(k, h)| json!({"k": k, "h": h, "v": {"by": device}})).collect::<Vec<_>>(),
    })
    .to_string()
}

fn snapshot(device: &str, records: &[(&str, &str)]) -> String {
    let records: serde_json::Map<String, Value> = records
        .iter()
        .map(|(k, h)| {
            (
                (*k).to_owned(),
                json!({"h": h, "v": {"by": device}, "o": [device, 1]}),
            )
        })
        .collect();
    json!({
        "v": 1,
        "kind": "snapshot",
        "device": device,
        "at": fixed_now(),
        "vv": {device: 1},
        "seen": {device: fixed_now()},
        "records": records,
    })
    .to_string()
}

fn pulled(payloads: &[String]) -> (ScopeState, Clock) {
    let folder = Folder::with(payloads);
    let mut state = ScopeState::default();
    let mut clock = Clock::with_now("HERE", None, fixed_now);
    pull(
        &mut state,
        &folder,
        "app",
        &mut clock,
        fixed_now(),
        &ScopeOptions::default(),
    )
    .unwrap();
    (state, clock)
}

#[test]
fn one_odd_stamp_skips_only_its_record_and_leaves_the_clock_alone() {
    let good = format_hlc(fixed_now() - 5_000, 0, "GOOD");
    for stamp in hostile_stamps() {
        let payloads = [
            log("EVIL", 1, &[("kv:a", &stamp), ("kv:b", &good)]),
            snapshot("WORSE", &[("kv:c", &stamp), ("kv:d", &good)]),
            log("GOOD", 1, &[("kv:e", &good)]),
        ];
        let (state, mut clock) = pulled(&payloads);
        let keys: Vec<&str> = state.records.keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 3, "{stamp:?}: {keys:?}");
        for key in ["kv:b", "kv:d", "kv:e"] {
            assert!(state.records.contains_key(key), "{stamp:?} lost {key}");
        }
        assert!(state.damaged.is_empty(), "{stamp:?} held a file as damaged");
        let next = clock.tick();
        assert_eq!(hlc_wall(&next), fixed_now(), "{stamp:?} moved the clock");
        assert!(next > good);
    }
}

struct Device {
    state: ScopeState,
    clock: Clock,
    local: IndexMap<String, Value>,
}

impl Device {
    fn new(clock: Clock) -> Device {
        Device {
            state: ScopeState::default(),
            clock,
            local: IndexMap::new(),
        }
    }

    fn cycle(&mut self, folder: &Folder) -> u64 {
        self.cycle_at(folder, fixed_now())
    }

    fn cycle_at(&mut self, folder: &Folder, at: i64) -> u64 {
        self.cycle_with(folder, at, ScopeOptions::default())
            .stamps_refused
    }

    fn cycle_with(&mut self, folder: &Folder, at: i64, options: ScopeOptions) -> CycleResult {
        let mut adapters: Vec<Box<dyn Adapter>> = vec![Box::new(Kv {
            local: self.local.clone(),
        })];
        let now = move || at;
        let device = self.clock.device().to_owned();
        let cycle = sync_scope(SyncScopeArgs {
            scope: "app",
            state: &mut self.state,
            transport: folder,
            adapters: &mut adapters,
            clock: &mut self.clock,
            device: &device,
            now: &now,
            options,
        })
        .unwrap();
        self.local = self.state.visible("kv:");
        cycle
    }
}

#[test]
fn a_device_25_hours_ahead_still_converges() {
    let ahead = format_hlc(fixed_now() + 25 * HOUR, 0, "AHEAD");
    let folder = Folder::with(&[log("AHEAD", 1, &[("kv:x", &ahead)])]);
    let mut here = Device::new(Clock::with_now("HERE", None, fixed_now));
    assert_eq!(here.cycle(&folder), 0);
    assert_eq!(here.state.records["kv:x"].h, ahead);
    assert_eq!(here.local["kv:x"], json!({"by": "AHEAD"}));
    here.local.insert("kv:x".into(), json!({"by": "HERE"}));
    here.cycle(&folder);
    assert!(here.state.records["kv:x"].h > ahead, "the later edit wins");
    assert_eq!(here.state.records["kv:x"].v, json!({"by": "HERE"}));
    let mut fresh = Device::new(Clock::with_now("FRESH", None, fixed_now));
    fresh.cycle(&folder);
    assert_eq!(
        fresh.local["kv:x"],
        json!({"by": "HERE"}),
        "another device converges"
    );
}

#[test]
fn a_restored_clock_still_lets_a_local_edit_beat_a_future_stamp() {
    let ahead = format_hlc(fixed_now() + 25 * HOUR, 0, "AHEAD");
    let folder = Folder::with(&[log("AHEAD", 1, &[("kv:x", &ahead)])]);
    let mut here = Device::new(Clock::with_now("HERE", None, fixed_now));
    here.cycle(&folder);
    let saved = here.clock.last();
    here.clock = Clock::with_now("HERE", Some(&saved), fixed_now);
    here.local.insert("kv:x".into(), json!({"by": "HERE"}));
    let before = folder.files.borrow().len();
    here.cycle(&folder);
    assert!(
        folder.files.borrow().len() > before,
        "the edit was published"
    );
    assert!(here.state.records["kv:x"].h > ahead);
    assert_eq!(here.state.records["kv:x"].v, json!({"by": "HERE"}));
}

fn wall_digits(wall: i64) -> String {
    format_hlc(wall, 0, "x")[..9].to_owned()
}

const OLD_WALL: i64 = 1_790_000_000_000;

fn old_wall() -> i64 {
    OLD_WALL
}

fn a_day_before_the_old_wall() -> i64 {
    OLD_WALL - DAY
}

#[test]
fn the_old_clocks_long_counter_reads_in_order_and_is_never_written() {
    let past_last = format!("{}.10005.b", wall_digits(OLD_WALL));
    let mut clock = Clock::with_now("a", Some(&past_last), old_wall);
    let next = clock.tick();
    assert!(past_last < next, "{past_last} < {next}");
    assert_eq!(next.split('.').nth(1).unwrap().len(), 4, "{next}");
    let near_last = format!("{}.zzzy.b", wall_digits(OLD_WALL));
    let mut held_back = Clock::with_now("a", Some(&near_last), a_day_before_the_old_wall);
    let mut stamps = vec![near_last];
    stamps.extend((0..4).map(|_| held_back.tick()));
    for pair in stamps.windows(2) {
        assert!(pair[0] < pair[1], "{} < {}", pair[0], pair[1]);
    }
    for h in &stamps {
        assert_eq!(h.split('.').nth(1).unwrap().len(), 4, "{h}");
    }
    assert_eq!(hlc_wall(stamps.last().unwrap()), OLD_WALL + 1);
    assert_eq!(clock.last().split('.').nth(1).unwrap().len(), 4);
    let (state, _) = pulled(&[log("legacy", 1, &[("kv:old", "000000001.10000.legacy")])]);
    assert_eq!(state.records["kv:old"].h, "000000001.10000.legacy");
    assert!(state.damaged.is_empty());
}

fn compacting() -> ScopeOptions<'static> {
    ScopeOptions {
        compact_after_files: 0,
        compact_after_logs: 1,
        prune_grace: 0,
        compact_interval: 0,
        ..ScopeOptions::default()
    }
}

fn cycle_compacting(here: &mut Device, folder: &Folder) -> (bool, u64) {
    let cycle = here.cycle_with(folder, fixed_now(), compacting());
    (cycle.compacted, cycle.stamps_refused)
}

#[test]
fn compaction_keeps_the_file_of_a_record_whose_stamp_could_not_be_read() {
    let good = format_hlc(fixed_now() - 5_000, 0, "GOOD");
    let odd = "0mwwsalis.0000000000000.EVIL";
    let folder = Folder::with(&[
        log("EVIL", 1, &[("kv:a", odd), ("kv:b", &good)]),
        snapshot("WORSE", &[("kv:c", odd), ("kv:d", &good)]),
        log("GOOD", 1, &[("kv:e", &good)]),
    ]);
    let ids: Vec<String> = folder.files.borrow().keys().cloned().collect();
    let (evil_log, worse_snapshot, good_log) = (&ids[0], &ids[1], &ids[2]);
    let mut here = Device::new(Clock::with_now("HERE", None, fixed_now));
    here.local.insert("kv:mine".into(), json!({"by": "HERE"}));
    let (compacted, refused) = cycle_compacting(&mut here, &folder);
    assert!(compacted, "the cycle compacted");
    assert_eq!(refused, 2);
    for key in ["kv:b", "kv:d", "kv:e", "kv:mine"] {
        assert!(here.state.records.contains_key(key), "{key} merged");
    }
    for key in ["kv:a", "kv:c"] {
        assert!(!here.state.records.contains_key(key), "{key} was skipped");
    }
    assert!(
        !folder.files.borrow().contains_key(good_log),
        "a fully read log is still retired"
    );
    for round in 0..2 {
        let files = folder.files.borrow().clone();
        assert!(
            files.contains_key(evil_log),
            "round {round}: the log holding the skipped record was pruned"
        );
        assert!(
            files.contains_key(worse_snapshot),
            "round {round}: the snapshot holding the skipped record was pruned"
        );
        assert!(!here.state.vv.get("EVIL").is_some_and(|s| *s >= 1));
        assert!(!here.state.vv.get("WORSE").is_some_and(|s| *s >= 1));
        here.local
            .insert("kv:mine".into(), json!({"by": format!("HERE {round}")}));
        let (_, refused) = cycle_compacting(&mut here, &folder);
        assert_eq!(refused, 0, "a held file is not read again every cycle");
    }
    let mut fresh = Device::new(Clock::with_now("FRESH", None, fixed_now));
    cycle_compacting(&mut fresh, &folder);
    for key in ["kv:b", "kv:d", "kv:e", "kv:mine"] {
        assert!(fresh.state.records.contains_key(key), "{key} reached FRESH");
    }
    assert!(folder.files.borrow().contains_key(evil_log));
    assert!(folder.files.borrow().contains_key(worse_snapshot));
}

fn log_at(device: &str, seq: u64, at: i64, ops: &[(&str, &str)]) -> String {
    json!({
        "v": 1,
        "kind": "log",
        "device": device,
        "seq": seq,
        "at": at,
        "ops": ops.iter().map(|(k, h)| json!({"k": k, "h": h, "v": {"by": device}})).collect::<Vec<_>>(),
    })
    .to_string()
}

fn pull_at(state: &mut ScopeState, folder: &Folder, now: i64) -> u64 {
    let mut clock = Clock::with_clock("HERE", None, Arc::new(move || now));
    let served_before = *folder.served.borrow();
    pull(
        state,
        folder,
        "app",
        &mut clock,
        now,
        &ScopeOptions::default(),
    )
    .unwrap();
    *folder.served.borrow() - served_before
}

#[test]
fn a_record_stamped_past_the_lead_is_retried_once_the_clock_catches_up() {
    let far = format_hlc(fixed_now() + 40 * DAY, 0, "AHEAD");
    let good = format_hlc(fixed_now() - 5_000, 0, "AHEAD");
    let folder = Folder::with(&[
        log("AHEAD", 1, &[("kv:far", &far), ("kv:near", &good)]),
        snapshot("WORSE", &[("kv:snap", &far)]),
    ]);
    let mut state = ScopeState::default();
    assert_eq!(pull_at(&mut state, &folder, fixed_now()), 2);
    for (now, label) in [
        (fixed_now(), "the next cycle"),
        (fixed_now() + 9 * DAY, "9 days later"),
    ] {
        assert_eq!(
            pull_at(&mut state, &folder, now),
            0,
            "{label}: a held file is read again before its retry time"
        );
        assert!(state.records.contains_key("kv:near"));
        assert!(!state.records.contains_key("kv:far"));
        assert!(!state.records.contains_key("kv:snap"));
        assert_eq!(state.vv.get("AHEAD").copied().unwrap_or(0), 0, "{label}");
        assert_eq!(state.vv.get("WORSE").copied().unwrap_or(0), 0, "{label}");
    }
    let later = fixed_now() + 11 * DAY;
    assert_eq!(pull_at(&mut state, &folder, later), 2);
    assert_eq!(state.records["kv:far"].h, far);
    assert_eq!(state.records["kv:snap"].h, far);
    assert_eq!(state.vv["AHEAD"], 1);
    assert_eq!(state.vv["WORSE"], 1);
    assert!(state.extra.is_empty());
    assert!(state.held.is_empty());
    assert_eq!(
        pull_at(&mut state, &folder, later),
        0,
        "an applied file is not read again"
    );
}

#[test]
fn a_stamp_from_the_year_9999_takes_no_read_budget_however_many_cycles_pass() {
    let year_9999 = format_hlc(253_402_300_799_000, 0, "AHEAD");
    let good = format_hlc(fixed_now() - 5_000, 0, "NEWER");
    let held = log("AHEAD", 1, &[("kv:far", &year_9999)]);
    let newer = |seq: u64| log("NEWER", seq, &[(&format!("kv:{seq:03}"), &good)]);
    let folder = Folder::with_budget(
        std::slice::from_ref(&held),
        held.len() + newer(100).len() - 1,
    );
    let mut here = Device::new(Clock::with_now("HERE", None, fixed_now));
    assert_eq!(here.cycle(&folder), 1);
    for seq in 100..200 {
        let served = *folder.served.borrow();
        folder.write("app", &newer(seq)).unwrap();
        assert_eq!(here.cycle(&folder), 0);
        assert_eq!(*folder.served.borrow() - served, 1, "log {seq}");
        assert!(here.state.records.contains_key(&format!("kv:{seq:03}")));
    }
    assert!(!here.state.records.contains_key("kv:far"));
    assert_eq!(here.state.held.len(), 1);
}

fn device_with_a_movable_clock() -> (Device, Arc<AtomicI64>) {
    let wall = Arc::new(AtomicI64::new(fixed_now()));
    let read = Arc::clone(&wall);
    let clock = Clock::with_clock("HERE", None, Arc::new(move || read.load(Ordering::Relaxed)));
    (Device::new(clock), wall)
}

#[test]
fn a_mixed_file_lands_each_record_in_its_time_and_counts_each_refusal_once() {
    let near = format_hlc(fixed_now() - 5_000, 0, "AHEAD");
    let far = format_hlc(fixed_now() + 40 * DAY, 0, "AHEAD");
    let farther = format_hlc(fixed_now() + 800 * DAY, 0, "AHEAD");
    let ops = [
        ("kv:near", near.as_str()),
        ("kv:far", &far),
        ("kv:farther", &farther),
        ("kv:odd", "garbage"),
    ];
    let folder = Folder::with(&[log("AHEAD", 1, &ops)]);
    let (mut here, wall) = device_with_a_movable_clock();
    for (days, refused, landed) in [
        (0, 3, &["kv:near"][..]),
        (9, 0, &["kv:near"]),
        (11, 0, &["kv:near", "kv:far"]),
        (769, 0, &["kv:near", "kv:far"]),
        (771, 0, &["kv:near", "kv:far", "kv:farther"]),
    ] {
        let at = fixed_now() + days * DAY;
        wall.store(at, Ordering::Relaxed);
        assert_eq!(here.cycle_at(&folder, at), refused, "day {days}");
        let keys: Vec<&str> = here.state.records.keys().map(String::as_str).collect();
        assert_eq!(keys, landed, "day {days}");
        assert_eq!(here.state.vv.get("AHEAD").copied().unwrap_or(0), 0);
    }
    assert!(here.state.held.is_empty());
}

#[test]
fn reading_a_held_file_again_does_not_bring_back_what_was_deleted_since() {
    let near = format_hlc(fixed_now() - 5_000, 0, "AHEAD");
    let far = format_hlc(fixed_now() + 40 * DAY, 0, "AHEAD");
    let records = [("kv:near", near.as_str()), ("kv:far", &far)];
    for payload in [log("AHEAD", 1, &records), snapshot("AHEAD", &records)] {
        let folder = Folder::with(&[payload]);
        let (mut here, wall) = device_with_a_movable_clock();
        here.cycle(&folder);
        here.local.shift_remove("kv:near").unwrap();
        for days in [0, 5] {
            let at = fixed_now() + days * DAY;
            wall.store(at, Ordering::Relaxed);
            here.local.insert("kv:mine".into(), json!({"day": days}));
            let options = ScopeOptions {
                tombstone_ttl: DAY,
                ..compacting()
            };
            here.cycle_with(&folder, at, options);
        }
        assert!(!here.state.records.contains_key("kv:near"));
        let later = fixed_now() + 11 * DAY;
        wall.store(later, Ordering::Relaxed);
        here.cycle_at(&folder, later);
        assert!(here.state.records.contains_key("kv:far"));
        assert!(!here.state.records.contains_key("kv:near"));
    }
}

#[test]
fn a_clock_far_behind_loses_nothing_once_it_is_set_right() {
    let good = format_hlc(fixed_now() - 5_000, 0, "GOOD");
    for behind in [fixed_now() - 2 * 365 * DAY, 978_307_200_000, 0] {
        let folder = Folder::with(&[
            log("GOOD", 1, &[("kv:a", &good)]),
            snapshot("OTHER", &[("kv:b", &good)]),
        ]);
        let mut state = ScopeState::default();
        assert_eq!(pull_at(&mut state, &folder, behind), 2);
        assert!(state.records.is_empty());
        let mut state = ScopeState::from_value(&state.to_value()).unwrap();
        assert_eq!(pull_at(&mut state, &folder, behind + DAY), 0);
        assert_eq!(pull_at(&mut state, &folder, fixed_now()), 2);
        assert!(state.records.contains_key("kv:a"));
        assert!(state.records.contains_key("kv:b"));
        assert_eq!((state.vv["GOOD"], state.vv["OTHER"]), (1, 1));
    }
}

#[test]
fn logs_behind_a_held_record_keep_bounded_state_and_catch_up_after() {
    let far = format_hlc(fixed_now() + 40 * DAY, 0, "AHEAD");
    let good = format_hlc(fixed_now() - 5_000, 0, "AHEAD");
    let later_logs = MOST_HELD_SEQS as u64 + 500;
    let mut payloads = vec![log_at("AHEAD", 1, fixed_now(), &[("kv:far", &far)])];
    payloads.extend(
        (2..=later_logs + 1).map(|seq| log_at("AHEAD", seq, fixed_now(), &[("kv:near", &good)])),
    );
    let folder = Folder::with(&payloads);
    let mut state = ScopeState::default();
    pull_at(&mut state, &folder, fixed_now());
    assert_eq!(state.vv.get("AHEAD").copied().unwrap_or(0), 0);
    assert!(state.extra["AHEAD"].len() <= MOST_HELD_SEQS);
    assert_eq!(
        pull_at(&mut state, &folder, fixed_now()),
        0,
        "nothing is read again before the held log's retry time"
    );
    assert!(state.extra["AHEAD"].len() <= MOST_HELD_SEQS);
    pull_at(&mut state, &folder, fixed_now() + 11 * DAY);
    assert_eq!(state.records["kv:far"].h, far);
    assert_eq!(state.vv["AHEAD"], MOST_HELD_SEQS as u64 + 1);
    assert!(state.extra.is_empty());
}
