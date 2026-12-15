mod common;

use ardia_state::actions::{Action, Topics};
use ardia_state::bookmarks::BookmarkTree;
use ardia_state::downloads::{Download, DownloadList};
use ardia_state::history::{History, HistoryEntry};
use ardia_state::ids::{IdGen, ProfileId};
use ardia_state::model::Millis;
use ardia_state::persistence::DataDir;
use ardia_state::persistence::documents;
use ardia_state::persistence::session::LoadOptions;
use ardia_state::state::BrowserState;
use ardia_state::store::{BrowserStore, Interest};
use ardia_state::windows::WindowKind;
use common::World;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn count_allocation() {
    let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

const START: f64 = 1_795_624_452_665.0;
const NOW: Millis = 1_795_656_501_578;
const TOTAL: f64 = 600_000_000.0;
const MB: f64 = 1_048_576.0;

fn saved_row(i: usize) -> Download {
    serde_json::from_value(json!({
        "id": format!("row-{i}"),
        "url": format!("https://cdn{}.example.com/releases/{i}/package-{i}.zip", i % 37),
        "filename": format!("package-{i}.zip"),
        "path": format!("/Users/me/Downloads/package-{i}.zip"),
        "state": if i % 9 == 4 { "cancelled" } else { "finished" },
        "paused": false,
        "received": MB * (i % 50 + 1) as f64,
        "total": MB * (i % 50 + 1) as f64,
        "speed": 0,
        "mimeType": "application/zip",
        "profile": "",
        "startTime": START - i as f64 * 60_000.0,
        "sha256": format!("{i:064x}"),
        "error": null,
    }))
    .unwrap()
}

fn live(received: f64, speed: f64) -> Download {
    serde_json::from_value(json!({
        "id": "live",
        "url": "https://cdn.example.com/releases/big/installer.dmg",
        "filename": "installer.dmg",
        "path": "/Users/me/Downloads/installer.dmg",
        "state": "downloading",
        "paused": false,
        "received": received,
        "total": TOTAL,
        "speed": speed,
        "mimeType": "application/x-apple-diskimage",
        "profile": "",
        "startTime": START + 1_000.0,
    }))
    .unwrap()
}

fn tick(i: usize) -> Action {
    Action::UpsertDownload {
        download: Box::new(live(MB * (i + 1) as f64, MB + i as f64)),
    }
}

fn finish() -> Action {
    let mut done = live(TOTAL, 0.0);
    done.state = ardia_state::downloads::DownloadState::Finished;
    Action::UpsertDownload {
        download: Box::new(done),
    }
}

fn history(n: usize) -> History {
    History::from_entries((0..n).map(|i| {
        let last = NOW - (i as i64) * 60_000;
        HistoryEntry {
            url: format!("https://site-{}.example.org/path/{i}/index.html", i % 5_000),
            title: format!("Article Alpha Beta Gamma {i}"),
            favicon: None,
            visits: (i % 40) as u32 + 1,
            last_visit: last,
            visit_times: (0..10).map(|k| last - k * 3_600_000).collect(),
        }
    }))
}

fn bookmarks(engine: &str, n: usize) -> BookmarkTree {
    let mut tree = BookmarkTree::new(engine, NOW);
    let ids = IdGen::with_launch("bench-bm");
    let bar = tree.bar();
    for i in 0..n {
        tree.add_url(
            &ids,
            &bar,
            None,
            &format!("Bookmark {i}"),
            &format!("https://bm-{i}.example.com/item/{i}"),
            NOW - i as i64,
        )
        .unwrap();
    }
    tree
}

struct Scale {
    name: &'static str,
    profiles: usize,
    tabs_per_profile: usize,
    history: usize,
    bookmarks: usize,
    downloads: usize,
}

const REALISTIC: Scale = Scale {
    name: "realistic",
    profiles: 3,
    tabs_per_profile: 400,
    history: 5_000,
    bookmarks: 1_000,
    downloads: 1_000,
};

const STRESS: Scale = Scale {
    name: "stress",
    profiles: 4,
    tabs_per_profile: 500,
    history: 100_000,
    bookmarks: 5_000,
    downloads: 5_000,
};

fn world(scale: &Scale) -> World {
    let mut w = World::new();
    let mut profiles = vec![w.default_profile()];
    for p in 1..scale.profiles {
        profiles.push(
            w.act(Action::CreateProfile {
                name: format!("Profile {p}"),
                color: None,
                icon: None,
            })
            .profile
            .unwrap(),
        );
    }
    for (p, profile) in profiles.iter().enumerate() {
        let window = w
            .act(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(profile.clone()),
                url: Some(format!("https://p{p}.example.com/0")),
                frame: None,
            })
            .window
            .unwrap();
        for t in 1..scale.tabs_per_profile {
            w.open_tab(&window, &format!("https://p{p}-site{t}.example.com/page"));
        }
    }
    w
}

fn with_downloads(state: &mut BrowserState, n: usize) {
    state.downloads = Arc::new(DownloadList::from_saved((0..n).map(saved_row).collect()));
}

fn store_at(dir: &std::path::Path, scale: &Scale) -> BrowserStore {
    let mut w = world(scale);
    with_downloads(&mut w.state, scale.downloads);
    let (store, _) = BrowserStore::open(DataDir::new(dir), LoadOptions::default()).unwrap();
    store.replace(w.state);
    let state = store.snapshot();
    let profile: ProfileId = state.profile_order[0].clone();
    let engine = state.engine_profile(&profile);
    store.replace_history_if_current(&profile, &engine, None, Arc::new(history(scale.history)));
    store.replace_bookmarks_if_current(
        &engine,
        state.bookmarks.get(&engine),
        Arc::new(bookmarks(&engine, scale.bookmarks)),
    );
    store.dispatch(tick(0)).unwrap();
    assert!(store.flush(Duration::from_secs(30)));
    store
}

fn median_and_spread(mut spent: Vec<f64>) -> (f64, f64, f64) {
    spent.sort_by(f64::total_cmp);
    let at = |q: f64| spent[((spent.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.1), at(0.9))
}

fn report(name: &str, spent: Vec<f64>) {
    let (median, p10, p90) = median_and_spread(spent);
    println!("BENCH {name}_us median={median:.3} p10={p10:.3} p90={p90:.3}");
}

fn reduce_ticks(state: &BrowserState, runs: usize) -> (Vec<f64>, u64) {
    let ids = IdGen::with_launch("bench");
    let (mut current, _) = state.reduce(tick(0), NOW, &ids).unwrap();
    let mut spent = Vec::with_capacity(runs);
    let mut allocated = 0;
    for i in 1..=runs {
        let before = allocations();
        let began = Instant::now();
        let (next, out) = current.reduce(tick(i), NOW + i as i64, &ids).unwrap();
        current = black_box(next);
        drop(black_box(out));
        spent.push(began.elapsed().as_secs_f64() * 1e6);
        allocated += allocations() - before;
    }
    (spent, allocated / runs as u64)
}

fn dispatch_ticks(store: &BrowserStore, runs: usize) -> (Vec<f64>, u64) {
    let seen = Arc::new(AtomicU64::new(0));
    let heard = Arc::clone(&seen);
    let _listener = store.subscribe(Interest::Topics(Topics::DOWNLOADS), move |update| {
        let shown = update.state.downloads.get("live").map(|d| d.received);
        heard.fetch_add(shown.map_or(0, |r| r as u64 & 1) + 1, Ordering::Relaxed);
    });
    store.hold_saves();
    let mut spent = Vec::with_capacity(runs);
    let mut allocated = 0;
    for i in 1..=runs {
        let before = allocations();
        let began = Instant::now();
        store.dispatch(tick(i)).unwrap();
        spent.push(began.elapsed().as_secs_f64() * 1e6);
        allocated += allocations() - before;
    }
    store.release_saves();
    assert!(seen.load(Ordering::Relaxed) >= runs as u64);
    (spent, allocated / runs as u64)
}

#[test]
fn bench_download_progress_timing() {
    if std::env::var_os("ARDIA_RUNTIME_BENCH").is_none() {
        return;
    }
    for scale in [&REALISTIC, &STRESS] {
        let base = world(scale);
        for rows in [100, 1_000, 5_000] {
            if scale.name == "stress" && rows != scale.downloads {
                continue;
            }
            let mut state = base.state.clone();
            with_downloads(&mut state, rows);
            let (spent, allocated) = reduce_ticks(&state, 300);
            report(&format!("reduce_tick_{}_rows{rows}", scale.name), spent);
            println!(
                "BENCH reduce_tick_{}_rows{rows}_allocs value={allocated}",
                scale.name
            );
        }
        let dir = tempfile::tempdir().unwrap();
        let store = store_at(dir.path(), scale);
        let (spent, allocated) = dispatch_ticks(&store, 300);
        report(&format!("dispatch_tick_{}", scale.name), spent);
        println!(
            "BENCH dispatch_tick_{}_allocs value={allocated}",
            scale.name
        );
        let list = store.snapshot().downloads.clone();
        let saving = tempfile::tempdir().unwrap();
        let target = DataDir::new(saving.path());
        let mut spent = Vec::new();
        let mut bytes = 0;
        let mut allocated = 0;
        for _ in 0..15 {
            let before = allocations();
            let began = Instant::now();
            bytes = documents::save_downloads(&target, &list).unwrap().unwrap();
            spent.push(began.elapsed().as_secs_f64() * 1e6);
            allocated = allocations() - before;
        }
        report(&format!("save_downloads_{}", scale.name), spent);
        println!("BENCH save_downloads_{}_bytes value={bytes}", scale.name);
        println!(
            "BENCH save_downloads_{}_allocs value={allocated}",
            scale.name
        );
    }
}

fn progress_writes(rows: usize, ticks: usize) -> (u64, u64, u64) {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    let mut state = (*store.snapshot()).clone();
    with_downloads(&mut state, rows);
    store.replace(state);
    assert!(store.flush(Duration::from_secs(10)));
    let seen = Arc::new(AtomicU64::new(0));
    let heard = Arc::clone(&seen);
    let _listener = store.subscribe(Interest::Topics(Topics::DOWNLOADS), move |_| {
        heard.fetch_add(1, Ordering::Relaxed);
    });
    let base = store.download_history_writes();
    for i in 0..ticks {
        store.dispatch(tick(i)).unwrap();
        assert!(store.flush(Duration::from_secs(10)));
    }
    store.dispatch(finish()).unwrap();
    assert!(store.flush(Duration::from_secs(10)));
    let done = store.download_history_writes();
    (
        done.writes - base.writes,
        done.bytes - base.bytes,
        seen.load(Ordering::Relaxed),
    )
}

#[test]
fn bench_download_progress_counts() {
    if std::env::var_os("ARDIA_RUNTIME_BENCH").is_none() {
        return;
    }
    let (writes, bytes, updates) = progress_writes(1_000, 600);
    println!("BENCH progress_writes_rows1000_ticks600 value={writes}");
    println!("BENCH progress_bytes_rows1000_ticks600 value={bytes}");
    println!("BENCH progress_updates_rows1000_ticks600 value={updates}");
}

#[test]
fn bench_download_progress_wall_clock() {
    if std::env::var_os("ARDIA_RUNTIME_BENCH").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = store_at(dir.path(), &REALISTIC);
    let base = store.download_history_writes();
    let began = Instant::now();
    let mut i = 1;
    while began.elapsed() < Duration::from_secs(5) {
        store.dispatch(tick(i)).unwrap();
        i += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
    store.dispatch(finish()).unwrap();
    assert!(store.flush(Duration::from_secs(10)));
    let done = store.download_history_writes();
    println!(
        "BENCH wall_clock_writes_5s value={} bytes={} ticks={i}",
        done.writes - base.writes,
        done.bytes - base.bytes
    );
}
