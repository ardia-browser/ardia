use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ardia_state::history::{History, HistoryEntry};
use ardia_state::sync_engine::scope::ScopeState;
use ardia_state::{BrowserState, ProfileId};
use ardia_sync_protocol::history::{DAY_MS, HISTORY_WINDOW_MS};
use parking_lot::Mutex;
use rayon::prelude::*;
use serde_json::json;

use super::{HISTORY, HistoryAdapter, history_value};
use crate::adapters::CycleContext;
use crate::adapters::data_engine::{fake, install};
use crate::adapters::tests_support::{MemoryTransport, run_cycle_with_clock};

const PAGES: usize = 4;
const LIMIT: usize = 2;
const LONG_AGO: i64 = 75 * DAY_MS;
const NAMES: [&str; 3] = ["AAAA", "BBBB", "CCCC"];

type Pages = BTreeSet<usize>;
type Database = BTreeMap<String, Vec<i64>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Visit(usize, usize),
    Import(usize, usize),
    Delete(usize, usize),
    DeleteSite(usize),
    ClearOld(usize),
    ClearRecent(usize),
    ClearAll(usize),
    Restart(usize),
    Reload(usize),
    Rejoin(usize),
    Sync(usize),
    WeeksPass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    MarkedKept(&'static str, usize),
    MissedDeletion(&'static str, usize),
    Lost(&'static str, usize),
    Survived(&'static str, usize),
}

fn url(page: usize) -> String {
    format!("https://site{}.example/{page}", page / 2)
}

fn page_of(url: &str) -> usize {
    let name = url.trim_start_matches(HISTORY);
    (0..PAGES).find(|page| self::url(*page) == name).unwrap()
}

struct Device {
    name: &'static str,
    id: String,
    limit: usize,
    cx: CycleContext,
    engine: Arc<fake::FakeEngine>,
    scope: ScopeState,
    database: Arc<Mutex<Database>>,
    deleted: Pages,
    visited: Pages,
}

impl Device {
    fn new(name: &'static str, limit: usize) -> Self {
        let mut state = BrowserState::default();
        let engine = state.engine_profile(&ProfileId::default_profile());
        Arc::make_mut(&mut state.history).insert(engine, Arc::new(History::within(limit, [])));
        let (cx, engine) = fake::context(state, name);
        let database = Arc::new(Mutex::new(Database::new()));
        let stored = Arc::clone(&database);
        engine.answer(move |call, args| {
            let mut stored = stored.lock();
            match call {
                "ac_history_add" => {
                    for page in args["pages"].as_array().unwrap() {
                        let visits = stored
                            .entry(page["u"].as_str().unwrap().into())
                            .or_default();
                        let added = page["v"].as_array().unwrap().iter();
                        visits.extend(added.map(|at| at.as_i64().unwrap()));
                        visits.sort_unstable();
                    }
                }
                "ac_history_delete_urls" => {
                    for url in args["urls"].as_array().unwrap() {
                        stored.remove(url.as_str().unwrap());
                    }
                }
                _ => {}
            }
            Some(json!({}))
        });
        Device {
            name,
            id: name.to_owned(),
            limit,
            cx,
            engine,
            scope: ScopeState::default(),
            database,
            deleted: Pages::new(),
            visited: Pages::new(),
        }
    }

    fn sends_visits_of(&self, page: usize) -> bool {
        let key = format!("{HISTORY}{}", url(page));
        let record = self.scope.records.get(&key);
        let sent = history_value(self.scope.base_value(&key).as_ref());
        let sent = sent.map_or_else(Vec::new, |value| value.vt);
        let history = self.history();
        let listed = history.get(&url(page));
        (self.visited.contains(&page) || record.is_none_or(|record| !record.v.is_null()))
            && listed.is_some_and(|page| page.visit_times.iter().any(|at| !sent.contains(at)))
    }

    fn history(&self) -> Arc<History> {
        let state = self.cx.host.state();
        Arc::clone(state.history_of(&ProfileId::default_profile()).unwrap())
    }

    fn edit(&self, change: impl Fn(&mut History)) {
        self.cx.host.update_state(|state| {
            let mut next = state.clone();
            let engine = next.engine_profile(&ProfileId::default_profile());
            Arc::make_mut(&mut next.history).edit(engine, |history| change(history));
            (Some(next), ())
        });
        self.cx.view.refresh();
    }

    fn visit(&mut self, page: usize, at: i64) {
        let visited = url(page);
        self.edit(|history| history.record_visit(&visited, "", None, at));
        let mut stored = self.database.lock();
        let visits = stored.entry(visited).or_default();
        visits.push(at);
        visits.sort_unstable();
        self.deleted.remove(&page);
        self.visited.insert(page);
    }

    fn clear(&mut self, from: i64, to: i64) -> Database {
        self.edit(|history| {
            history.remove_between(from, to);
        });
        let mut stored = self.database.lock();
        let within = |visits: &Vec<i64>| (from..to).contains(visits.last().unwrap());
        let (gone, kept) = std::mem::take(&mut *stored)
            .into_iter()
            .partition(|(_, visits)| within(visits));
        *stored = kept;
        gone
    }

    fn forget_memory(&self) {
        self.cx.memory.lock().clear();
        install(&self.cx, self.engine.clone());
    }

    fn load(&mut self, since: i64, restarts: bool) {
        let row = |(url, visits): (&String, &Vec<i64>)| HistoryEntry {
            url: url.clone(),
            title: String::new(),
            favicon: None,
            visits: visits.len() as u32,
            last_visit: *visits.last().unwrap(),
            visit_times: visits.clone(),
        };
        let mut rows: Vec<HistoryEntry> = self.database.lock().iter().map(row).collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.last_visit));
        let loaded = History::loaded(self.limit, rows, None, since);
        self.edit(|history| {
            let mut loaded = loaded.clone();
            if !restarts {
                loaded.carry_left_out(history);
            }
            *history = loaded;
        });
        if restarts {
            self.scope = self.scope.clone();
            self.forget_memory();
        }
    }
}

struct World {
    devices: Vec<Device>,
    transport: MemoryTransport,
    now: i64,
    ever_deleted: Pages,
    owed: Pages,
    slept: i64,
    faults: BTreeSet<Fault>,
}

impl World {
    fn new(limits: &[usize]) -> Self {
        let devices = NAMES.iter().zip(limits);
        let mut world = World {
            devices: devices
                .map(|(name, limit)| Device::new(name, *limit))
                .collect(),
            transport: MemoryTransport::default(),
            now: 1_795_000_000_000,
            ever_deleted: Pages::new(),
            owed: Pages::new(),
            slept: 0,
            faults: BTreeSet::new(),
        };
        for step in [Step::Visit(0, 0), Step::Visit(0, 1)] {
            world.take(step);
        }
        for _ in 0..2 {
            for device in 0..limits.len() {
                world.take(Step::Sync(device));
            }
        }
        world
    }

    fn since(&self) -> i64 {
        self.now - HISTORY_WINDOW_MS
    }

    fn deleted_by_a_person(&mut self, at: usize, gone: Database) {
        for url in gone.into_keys() {
            let page = page_of(&url);
            self.ever_deleted.insert(page);
            let device = &mut self.devices[at];
            device.deleted.insert(page);
            if device.scope.base.contains_key(&format!("{HISTORY}{url}")) {
                self.owed.insert(page);
            }
        }
    }

    fn take(&mut self, step: Step) {
        self.now += 1_000;
        let now = self.now;
        match step {
            Step::Visit(at, page) => {
                self.devices[at].visit(page, now);
                self.owed.remove(&page);
            }
            Step::Import(at, page) => {
                self.devices[at].visit(page, now - LONG_AGO);
                self.owed.remove(&page);
            }
            Step::Delete(at, page) => self.delete(at, &[page]),
            Step::DeleteSite(at) => self.delete(at, &[2, 3]),
            Step::ClearOld(at) => {
                let gone = self.devices[at].clear(i64::MIN, now - 30 * DAY_MS);
                self.deleted_by_a_person(at, gone);
            }
            Step::ClearRecent(at) => {
                let gone = self.devices[at].clear(now - 2_500, now + 1);
                self.deleted_by_a_person(at, gone);
            }
            Step::ClearAll(at) => {
                let gone = self.devices[at].clear(i64::MIN, now + 1);
                self.deleted_by_a_person(at, gone);
            }
            Step::Restart(at) | Step::Reload(at) => {
                let since = self.since();
                self.devices[at].load(since, matches!(step, Step::Restart(_)));
            }
            Step::Rejoin(at) => {
                let device = &mut self.devices[at];
                device.scope = ScopeState::default();
                device.id.push('x');
                device.forget_memory();
                for page in std::mem::take(&mut device.deleted) {
                    self.owed.remove(&page);
                }
            }
            Step::Sync(at) => self.sync(at),
            Step::WeeksPass => {
                self.now += 20 * DAY_MS;
                self.slept += 20 * DAY_MS;
                if self.slept > 40 * DAY_MS {
                    self.owed.clear();
                }
            }
        }
        for device in &self.devices {
            let history = device.history();
            assert!(history.len() <= device.limit);
            for page in 0..PAGES {
                let listed = history.get(&url(page)).is_some();
                assert!(!listed || history.dropped(&url(page)).is_none());
            }
        }
    }

    fn delete(&mut self, at: usize, pages: &[usize]) {
        let device = &self.devices[at];
        let stored = |page: &usize| device.database.lock().remove_entry(&url(*page));
        let gone: Database = pages.iter().filter_map(stored).collect();
        device.edit(|history| {
            for url in gone.keys() {
                history.remove(url);
            }
        });
        self.deleted_by_a_person(at, gone);
    }

    fn sync(&mut self, at: usize) {
        let (now, since) = (self.now, self.since());
        let device = &mut self.devices[at];
        self.owed.retain(|page| !device.sends_visits_of(*page));
        let before: Pages = device
            .database
            .lock()
            .keys()
            .map(|url| page_of(url))
            .collect();
        let base = |page: &usize| {
            let key = format!("{HISTORY}{}", url(*page));
            let known = history_value(device.scope.base_value(&key).as_ref())?;
            Some(known.last_visit())
        };
        let (due, aged): (Pages, Pages) = device
            .deleted
            .iter()
            .partition(|page| base(page).is_none_or(|last| last >= since));
        let due: Pages = due
            .into_iter()
            .filter(|page| base(page).is_some())
            .collect();
        self.owed.retain(|page| !aged.contains(page));
        let history = device.history();
        device
            .visited
            .retain(|page| history.get(&url(*page)).is_none());
        let written = self.transport.files_written();
        let adapter = HistoryAdapter::new(device.cx.clone(), ProfileId::default_profile())
            .with_clock(Arc::new(move || now));
        run_cycle_with_clock(
            &self.transport,
            "p:x",
            &mut device.scope,
            &device.id,
            vec![Box::new(adapter)],
            &move || now,
        );
        device.cx.view.refresh();
        let marked: Pages = self
            .transport
            .logged_after(written)
            .into_iter()
            .filter(|(_, value)| value.is_null())
            .map(|(key, _)| page_of(&key))
            .collect();
        let name = device.name;
        let kept = marked.difference(&device.deleted);
        let missed = due.difference(&marked);
        self.faults
            .extend(kept.map(|page| Fault::MarkedKept(name, *page)));
        self.faults
            .extend(missed.map(|page| Fault::MissedDeletion(name, *page)));
        device.deleted.clear();
        let after: Pages = device
            .database
            .lock()
            .keys()
            .map(|url| page_of(url))
            .collect();
        let lost = before.difference(&after);
        let lost = lost.filter(|page| !self.ever_deleted.contains(page));
        self.faults
            .extend(lost.map(|page| Fault::Lost(name, *page)));
    }

    fn finish(mut self) -> BTreeSet<Fault> {
        for _ in 0..3 {
            for at in 0..self.devices.len() {
                self.take(Step::Sync(at));
            }
        }
        for page in &self.owed {
            for device in &self.devices {
                let stored = device.database.lock().get(&url(*page)).cloned();
                let young = stored.is_some_and(|at| *at.last().unwrap() >= self.since());
                if young {
                    self.faults.insert(Fault::Survived(device.name, *page));
                }
            }
        }
        self.faults
    }
}

fn faults(limits: &[usize], path: &[Step]) -> BTreeSet<Fault> {
    let mut world = World::new(limits);
    for step in path {
        world.take(*step);
    }
    world.finish()
}

fn shortest(limits: &[usize], mut path: Vec<Step>) -> Vec<Step> {
    let mut at = 0;
    while at < path.len() {
        let mut shorter = path.clone();
        shorter.remove(at);
        if faults(limits, &shorter).is_empty() {
            at += 1;
        } else {
            (path, at) = (shorter, 0);
        }
    }
    path
}

fn assert_right(limits: &[usize], paths: impl ParallelIterator<Item = Vec<Step>>) {
    let wrong: Vec<Vec<Step>> = paths
        .filter(|path| !faults(limits, path).is_empty())
        .collect();
    let shown: BTreeSet<String> = wrong
        .iter()
        .take(12)
        .map(|path| shortest(limits, path.clone()))
        .map(|path| format!("{:?} after {path:?}", faults(limits, &path)))
        .collect();
    assert!(wrong.is_empty(), "{limits:?}, {}: {shown:#?}", wrong.len());
}

#[test]
fn every_short_sequence_marks_exactly_the_pages_a_person_deleted() {
    let steps = [
        Step::Visit(0, 0),
        Step::Visit(0, 2),
        Step::Visit(0, 3),
        Step::Import(0, 3),
        Step::Delete(0, 0),
        Step::Delete(0, 1),
        Step::DeleteSite(0),
        Step::ClearOld(0),
        Step::ClearRecent(0),
        Step::ClearAll(0),
        Step::Restart(0),
        Step::Rejoin(0),
        Step::Sync(0),
        Step::Sync(1),
        Step::Visit(1, 1),
        Step::Delete(1, 0),
        Step::WeeksPass,
    ];
    let count = steps.len();
    for other in [LIMIT, PAGES + 1] {
        let paths = (0..count.pow(4)).into_par_iter();
        let path = |pick| (0..4).map(move |at| steps[pick / count.pow(at) % count]);
        assert_right(&[LIMIT, other], paths.map(|pick| path(pick).collect()));
    }
}

#[test]
fn long_sequences_on_three_devices_mark_exactly_the_pages_a_person_deleted() {
    let paths = (1..=6_000u64).into_par_iter().map(|seed| {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % limit as u64) as usize
        };
        (0..24)
            .map(|_| {
                let (at, page) = (below(3), below(PAGES));
                match below(24) {
                    0..=5 => Step::Visit(at, page),
                    6 | 7 => Step::Import(at, page),
                    8 | 9 => Step::Delete(at, page),
                    10 => Step::DeleteSite(at),
                    11 => Step::ClearOld(at),
                    12 => Step::ClearRecent(at),
                    13 => Step::ClearAll(at),
                    14 => Step::Restart(at),
                    15 => Step::Reload(at),
                    16 => Step::Rejoin(at),
                    17 => Step::WeeksPass,
                    _ => Step::Sync(at),
                }
            })
            .collect()
    });
    assert_right(&[LIMIT, LIMIT + 1, PAGES + 1], paths);
}
