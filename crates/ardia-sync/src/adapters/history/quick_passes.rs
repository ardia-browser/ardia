use super::tests::{entry, state_with};
use super::*;
use crate::adapters::data_engine::fake;
use crate::adapters::tests_support::MemoryTransport;
use ardia_state::sync_engine::Clock;
use ardia_state::sync_engine::scope::{
    Listing, ScopeOptions, ScopeState, SyncScopeArgs, Transport, TransportError, sync_scope,
};

thread_local! {
    static CLOCK: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

struct Watched(HistoryAdapter, std::rc::Rc<std::cell::RefCell<Vec<bool>>>);

impl Adapter for Watched {
    fn prefix(&self) -> &str {
        self.0.prefix()
    }
    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let found = self.0.extract(cx);
        let quick = found.as_ref().map(|found| found.only_gone.is_some());
        assert!(quick != Some(true) || cx.state().applying.is_none());
        self.1.borrow_mut().extend(quick);
        found
    }
    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        self.0.apply(visible, changed, records)
    }
    fn apply_waits(&self) -> bool {
        self.0.apply_waits()
    }
    fn edited_at(&self, value: &Value) -> Option<i64> {
        self.0.edited_at(value)
    }
    fn extracts_only_from(&self) -> Option<u64> {
        self.0.extracts_only_from()
    }
    fn extract_uses_base(&self) -> bool {
        self.0.extract_uses_base()
    }
}

struct Refusing<'a>(&'a MemoryTransport, bool);

impl Transport for Refusing<'_> {
    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError> {
        if self.1 {
            return Err(TransportError::Failed("full".into()));
        }
        self.0.write(scope, payload)
    }
    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        self.0.read(scope, known)
    }
    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError> {
        self.0.remove(scope, ids)
    }
}

struct Device {
    cx: CycleContext,
    engine: Arc<fake::FakeEngine>,
    folder: MemoryTransport,
    scope: ScopeState,
    clock: Clock,
    quick: std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
}

impl Device {
    fn new(entries: Vec<HistoryEntry>) -> Device {
        let (cx, engine) = fake::context(state_with(entries), "AAAA");
        Device {
            cx,
            engine,
            folder: MemoryTransport::default(),
            scope: ScopeState::default(),
            clock: Clock::with_now("AAAA", None, || CLOCK.get()),
            quick: Default::default(),
        }
    }

    fn edit(&self, edit: impl Fn(&mut History)) {
        self.cx.host.update_state(|state| {
            let mut next = state.clone();
            let engine = state.engine_profile(&ProfileId::default_profile());
            edit(Arc::make_mut(
                Arc::make_mut(&mut next.history).entry(engine).or_default(),
            ));
            (Some(next), ())
        });
    }

    fn pass(&mut self, refuse: bool, cancel: bool) -> bool {
        let adapter = HistoryAdapter {
            cx: self.cx.clone(),
            profile: ProfileId::default_profile(),
            now: || CLOCK.get(),
        };
        sync_scope(SyncScopeArgs {
            scope: "p:x",
            state: &mut self.scope,
            transport: &Refusing(&self.folder, refuse),
            adapters: &mut [Box::new(Watched(adapter, self.quick.clone()))],
            clock: &mut self.clock,
            device: "AAAA",
            now: &|| CLOCK.get(),
            options: ScopeOptions {
                expired: Some(&expired),
                hold_apply: Some(&|| cancel),
                persist_applying: Some(Box::new(|_| Ok(()))),
                native_save_ms: 0.0,
                compact_after_files: 12,
                ..ScopeOptions::default()
            },
        })
        .is_ok()
    }

    fn full_pass(&mut self, refuse: bool, cancel: bool) -> bool {
        self.scope = self.scope.clone();
        self.pass(refuse, cancel)
    }
}

fn assert_same(quick: &Device, full: &Device, at: &str) {
    assert!(quick.scope == full.scope, "{at}");
    let saved = |device: &Device| {
        let mut saved = device.scope.to_value();
        for applying in saved["applying"].as_array_mut().into_iter().flatten() {
            applying.as_object_mut().unwrap().remove("done");
        }
        saved
    };
    assert_eq!(saved(quick), saved(full), "{at}");
    assert_eq!(quick.folder.all_ops(), full.folder.all_ops(), "{at}");
    let history = |device: &Device| {
        let state = device.cx.host.state();
        state.history_of(&ProfileId::default_profile()).cloned()
    };
    assert!(history(quick) == history(full), "{at}");
}

#[test]
fn a_quick_pass_finds_the_same_changes_as_a_full_pass() {
    let (mut quick_passes, mut passes) = (0, 0);
    for seed in 1..=60u64 {
        let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |n: u64| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            random % n
        };
        CLOCK.set(1_795_656_501_578);
        let mut devices = [Device::new(vec![]), Device::new(vec![])];
        let mut there = (String::new(), 0);
        for step in 0..250 {
            let now = CLOCK.get() + 1 + below(5_000) as i64;
            CLOCK.set(now);
            let page = below(40);
            let url = match page {
                0 => "file:///Users/ann/Taxes.pdf".to_owned(),
                1..=6 => format!("https://p{}.test", page / 2),
                7..=12 => format!("https://p{}.test/", (page - 6) / 2),
                _ => format!("https://p{page}.test/"),
            };
            let roll = below(40);
            if matches!(roll, 28..=30) {
                there = (url.clone(), now - 9_000);
            }
            let (cut, back) = (below(3) as i64, below(90 * 86_400_000) as i64);
            for device in &mut devices {
                match roll {
                    0..=16 => device.edit(|h| h.record_visit(&url, "Page", None, now - cut)),
                    17 | 18 => device.edit(|h| {
                        h.record_visit(&url, "Old", None, now - HISTORY_KEPT_MS + cut * 2_000);
                    }),
                    19 | 20 => device.edit(|h| {
                        h.update_visit_metadata(&url, &format!("T{step}"), None);
                    }),
                    21 => device.edit(|h| {
                        h.update_visit_metadata(&url, "", Some(&step.to_string()));
                    }),
                    22..=24 => device.edit(|h| {
                        h.remove(&url);
                    }),
                    25 => device.edit(|h| {
                        h.remove(&url);
                        h.record_visit(&url, "Again", None, now);
                    }),
                    26 => device.edit(|h| {
                        h.remove_between(now - back, i64::MAX);
                    }),
                    27 => device.edit(History::clear),
                    28..=30 => {
                        let value = json!({ "t": "There", "n": 3, "vt": [now - 9_000] });
                        let value = if cut == 0 { Value::Null } else { value };
                        let key = format!("{HISTORY}{url}");
                        device
                            .folder
                            .inject_at("p:x", "BBBB", now, vec![(&key, value)]);
                    }
                    31 => CLOCK.set(now + 86_400_000 * [1, 30, 91][cut as usize]),
                    32 => {
                        CLOCK.set(now - 60_000);
                        device.edit(|h| h.record_visit(&url, "Back", None, now - 60_000));
                    }
                    33 => device.scope = ScopeState::default(),
                    34 => {
                        let mut failing = device.engine.failing.lock();
                        if failing.is_empty() {
                            failing.push("ac_history_add".into());
                        } else {
                            failing.clear();
                        }
                    }
                    35 | 36 if there.1 > 0 => device.edit(|h| {
                        let same = entry(&there.0, "There", &[there.1]);
                        h.upsert(HistoryEntry { visits: 3, ..same });
                    }),
                    _ => {}
                }
            }
            let [quick, full] = &mut devices;
            if below(3) > 0 {
                let (refuse, cancel) = (below(9) == 0, below(9) == 0);
                let ran = quick.pass(refuse, cancel);
                assert_eq!(ran, full.full_pass(refuse, cancel));
                assert_same(quick, full, &format!("seed {seed} step {step}"));
            }
        }
        let ran = devices[0].quick.borrow();
        quick_passes += ran.iter().filter(|quick| **quick).count();
        passes += ran.len();
    }
    assert!(quick_passes * 4 > passes, "{quick_passes} of {passes}");
    assert!(quick_passes < passes);
}

#[test]
fn a_page_replaced_by_one_with_a_root_slash_leaves_the_other_devices() {
    CLOCK.set(1_795_656_501_578);
    let mut devices = [Device::new(vec![]), Device::new(vec![])];
    for device in &mut devices {
        device.edit(|h| h.record_visit("https://a.test?x", "", None, CLOCK.get()));
    }
    for step in 0..3 {
        let [quick, full] = &mut devices;
        assert!(quick.pass(false, false) && full.full_pass(false, false));
        assert_same(quick, full, &format!("step {step}"));
        CLOCK.set(CLOCK.get() + 1_000);
        if step == 1 {
            for device in &devices {
                device.edit(|h| {
                    h.clear();
                    h.record_visit("https://a.test/?x", "", None, CLOCK.get());
                });
            }
        }
    }
    let base = &devices[0].scope.base;
    assert!(!base.contains_key(&format!("{HISTORY}https://a.test?x")));
    assert!(base.contains_key(&format!("{HISTORY}https://a.test/?x")));
}

#[test]
fn pages_visited_between_two_passes_always_sync() {
    CLOCK.set(1_795_656_501_578);
    for others in [false, true] {
        let mut device = Device::new(vec![]);
        assert!(device.pass(false, false) && device.pass(false, false));
        for step in 0..200 {
            if others {
                let key = format!("{HISTORY}https://there{step}.test/");
                let value = json!({ "t": "", "n": 1, "vt": [CLOCK.get()] });
                device
                    .folder
                    .inject_at("p:x", "BBBB", CLOCK.get(), vec![(&key, value)]);
                device.engine.failing.lock().push("ac_history_add".into());
                device.pass(false, false);
                assert!(device.scope.unapplied.contains(&key), "{key}");
            }
            let urls = [0, 1].map(|n| format!("https://p{step}.test/{n}"));
            for url in &urls {
                device.edit(|h| h.record_visit(url, "", None, CLOCK.get()));
            }
            assert!(device.pass(false, false));
            for url in urls {
                let key = format!("{HISTORY}{url}");
                assert!(device.scope.base.contains_key(&key), "{key}");
            }
        }
    }
}

#[test]
fn a_pass_after_a_failed_or_cancelled_one_reads_everything() {
    CLOCK.set(1_795_656_501_578);
    let mut device = Device::new(vec![]);
    let mut visit_and_pass = |refuse, cancel| {
        CLOCK.set(CLOCK.get() + 1_000);
        let at = CLOCK.get();
        device.edit(|h| h.record_visit(&format!("https://p{at}.test/"), "", None, at));
        if cancel {
            let key = format!("{HISTORY}https://there{at}.test/");
            let value = json!({ "t": "", "n": 1, "vt": [at] });
            device
                .folder
                .inject_at("p:x", "BBBB", at, vec![(&key, value)]);
        }
        device.quick.borrow_mut().clear();
        assert_eq!(device.pass(refuse, cancel), !refuse);
        assert_eq!(device.scope.unapplied.is_empty(), !cancel);
        device.quick.borrow().first().copied()
    };
    for (refuse, cancel) in [(true, false), (false, true)] {
        for quick in [false, false, true] {
            let first = visit_and_pass(false, false);
            assert!(!quick || first == Some(true));
        }
        assert_eq!(visit_and_pass(refuse, cancel), Some(true));
        assert_eq!(visit_and_pass(false, false), Some(false));
    }
}

#[test]
fn a_full_history_that_drops_its_oldest_page_syncs_the_same_quickly() {
    CLOCK.set(1_795_656_501_578);
    let now = CLOCK.get();
    let rows: Vec<HistoryEntry> = (0..MAX_ENTRIES)
        .map(|i| {
            entry(
                &format!("https://p{i}.test/"),
                "",
                &[now - 1_000_000 + i as i64],
            )
        })
        .collect();
    let mut devices = [Device::new(rows.clone()), Device::new(rows)];
    for step in 0..9 {
        let now = now + step;
        CLOCK.set(now);
        for device in &mut devices {
            device.edit(|h| match step {
                0 | 1 => {}
                5 => assert!(h.remove("https://p500.test/")),
                8 => {
                    assert!(h.remove("https://p600.test/"));
                    h.record_visit("https://older.test/", "", None, now - 2_000_000);
                }
                _ => h.record_visit(&format!("https://new{step}.test/"), "", None, now),
            });
        }
        devices[0].quick.borrow_mut().clear();
        assert!(devices[0].pass(false, false));
        assert!(devices[1].full_pass(false, false));
        assert_same(&devices[0], &devices[1], &format!("step {step}"));
        let quick = devices[0].quick.borrow().first().copied();
        assert_eq!(quick, Some(matches!(step, 2..=4 | 6 | 7)), "step {step}");
    }
}

#[test]
#[ignore = "@serviroo until 2027-06-30: opt-in timing, cargo test --release -p ardia-sync one_visit_pass_timing -- --ignored --nocapture --test-threads=1"]
fn one_visit_pass_timing() {
    for rows in [1_000, 10_000, 100_000] {
        CLOCK.set(ardia_state::store::now_ms());
        let now = CLOCK.get();
        let entries = (0..rows)
            .map(|i| {
                let times: Vec<i64> = (0..3).map(|n| now - 9_000_000 + i * 50 + n * 9).collect();
                entry(
                    &format!("https://site{}.test/page/{i}", i % 700),
                    "A page",
                    &times,
                )
            })
            .collect();
        let mut device = Device::new(entries);
        assert!(device.pass(false, false) && device.pass(false, false));
        let mut took = Vec::new();
        for visit in 0..9 {
            CLOCK.set(now + visit);
            let url = format!("https://new{visit}.test/");
            device.edit(|h| h.record_visit(&url, "New", None, now + visit));
            let start = std::time::Instant::now();
            assert!(device.pass(false, false));
            took.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        took.sort_by(f64::total_cmp);
        println!(
            "{rows} rows: median {:.3} ms, {:.3} to {:.3} ms",
            took[4], took[0], took[8]
        );
    }
}
