use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_mobile::{Core, CoreConfig, CoreEvent, EventStream, Space, Tabs, TabsChange, UniFfiTag};
use ardia_mobile_store::history::Transition;
use ardia_mobile_store::navigation::NavigationCommit;
use ardia_mobile_store::{TabSpaces, TabsSnapshot};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn count_one() {
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

#[expect(
    unsafe_code,
    reason = "a counting allocator measures allocations per navigation commit"
)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_one();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        unsafe { System.dealloc(block, layout) };
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_one();
        unsafe { System.realloc(block, layout, size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.try_with(Cell::get).unwrap_or(0)
}

const SPACES: [&str; 3] = [
    "5A0E8C1F-0000-4000-8000-00000000A001",
    "5A0E8C1F-0000-4000-8000-00000000A002",
    "5A0E8C1F-0000-4000-8000-00000000A003",
];
const BUSY_TABS: usize = 16;
const WARMUP: usize = 20;
const COMMITS: usize = 200;

struct Scale {
    name: &'static str,
    tabs: usize,
    spaces: usize,
    visits: usize,
    bookmarks: usize,
}

const SCALES: [Scale; 3] = [
    Scale {
        name: "400",
        tabs: 400,
        spaces: 1,
        visits: 5_000,
        bookmarks: 1_000,
    },
    Scale {
        name: "3x400",
        tabs: 1_200,
        spaces: 3,
        visits: 5_000,
        bookmarks: 1_000,
    },
    Scale {
        name: "2000",
        tabs: 2_000,
        spaces: 3,
        visits: 100_000,
        bookmarks: 1_000,
    },
];

fn config(dir: &Path) -> CoreConfig {
    CoreConfig {
        data_dir: dir.join("Core").to_string_lossy().into_owned(),
        app_group_dir: None,
        legacy_expo_db: None,
        worker_threads: 1,
        check_integrity: true,
    }
}

fn tab_id(n: usize) -> String {
    format!("7B1D{n:04X}-0000-4000-8000-{n:012X}")
}

fn seed(dir: &Path, scale: &Scale) {
    let conn = rusqlite::Connection::open(dir.join("Core").join(ardia_mobile_store::DATABASE_FILE))
        .unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    {
        let mut insert = tx
            .prepare(
                "INSERT INTO tabs (id, url, title, created_ms, last_active_ms, archived_at_ms, position, \
                 space_id, favicon_url, theme_color, snapshot_file, origin, received_key, \
                 received_from_device, pinned_key) \
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9, NULL, 'link', NULL, NULL, NULL)",
            )
            .unwrap();
        for n in 0..scale.tabs {
            let site = n % 50;
            let space = (scale.spaces > 1).then(|| SPACES[n % scale.spaces]);
            let created = i64::try_from(n).unwrap() * 1000;
            insert
                .execute(rusqlite::params![
                    tab_id(n),
                    format!(
                        "https://www.publisher{site}.example/section/article-{n}?ref=feed&utm=mobile"
                    ),
                    format!("Article {n} about an interesting subject"),
                    created,
                    created + 500,
                    f64::from(u32::try_from(n).unwrap()),
                    space,
                    format!("https://www.publisher{site}.example/favicon.ico"),
                    (n % 3 == 0).then_some("#336699"),
                ])
                .unwrap();
        }
        let pages = (scale.visits * 3 / 10).max(1);
        let mut insert = tx
            .prepare(
                "INSERT INTO visits (url, title, visited_ms, space_id, transition) \
                 VALUES (?1, ?2, ?3, NULL, 'link')",
            )
            .unwrap();
        for n in 0..scale.visits {
            let page = (n * 7919) % pages;
            insert
                .execute(rusqlite::params![
                    format!("https://site{}.example/articles/{page}", page % 300),
                    format!("Article {page} about topic {}", page % 97),
                    1_000_000 + i64::try_from(n).unwrap() * 1000,
                ])
                .unwrap();
        }
        let mut insert = tx
            .prepare(
                "INSERT INTO bookmarks (id, parent_id, space_id, kind, title, url, position, updated_ms) \
                 VALUES (?1, NULL, NULL, 'bookmark', ?2, ?3, ?4, 1)",
            )
            .unwrap();
        for n in 0..scale.bookmarks {
            insert
                .execute(rusqlite::params![
                    format!("B00C{n:04X}-0000-4000-8000-{n:012X}"),
                    format!("Bookmark {n}"),
                    format!("https://bookmarked{}.example/page/{n}", n % 120),
                    f64::from(u32::try_from(n).unwrap()),
                ])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

async fn drain(events: &EventStream) {
    while let Ok(Some(_)) = tokio::time::timeout(Duration::ZERO, events.next()).await {}
}

async fn open(dir: &Path, scale: &Scale) -> Arc<Core> {
    Core::open(config(dir))
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
    seed(dir, scale);
    let core = Core::open(config(dir)).await.unwrap();
    if scale.spaces > 1 {
        core.tabs()
            .set_spaces(TabSpaces {
                current: Some(SPACES[0].to_owned()),
                default_id: Some(SPACES[0].to_owned()),
                known: SPACES[..scale.spaces]
                    .iter()
                    .map(|id| (*id).to_owned())
                    .collect(),
            })
            .unwrap();
    }
    core
}

fn cross<T>(value: T) -> (T, usize)
where
    T: uniffi::Lower<UniFfiTag> + uniffi::Lift<UniFfiTag>,
{
    let mut buffer = Vec::new();
    T::write(value, &mut buffer);
    let bytes = buffer.len();
    let lifted = T::try_read(&mut buffer.as_slice()).unwrap();
    (lifted, bytes)
}

#[derive(Default)]
struct Client {
    lists_spaces: bool,
    cached: Option<TabsSnapshot>,
    spaces: Vec<Space>,
    bytes: usize,
    full_reads: usize,
}

impl Client {
    fn handle(&mut self, tabs: &Tabs, event: CoreEvent) {
        let (event, bytes) = cross(event);
        self.bytes += bytes;
        if let CoreEvent::TabsChanged { revision } = event {
            self.sync(tabs, revision, None);
        }
    }

    fn sync(&mut self, tabs: &Tabs, revision: u64, change: Option<TabsChange>) {
        let current = self
            .cached
            .as_ref()
            .is_some_and(|cached| cached.revision >= revision);
        let patched = current
            || change
                .zip(self.cached.as_mut())
                .is_some_and(|(change, cached)| patch(cached, change));
        if !patched {
            let (fresh, bytes) = cross(tabs.snapshot());
            self.bytes += bytes;
            self.full_reads += 1;
            self.cached = Some(fresh);
        }
        if self.lists_spaces {
            let (spaces, bytes) = cross(tabs.spaces());
            self.bytes += bytes;
            self.spaces = spaces;
        }
    }
}

fn patch(cached: &mut TabsSnapshot, change: TabsChange) -> bool {
    if change.revision != cached.revision.saturating_add(1)
        || change.opened.is_some()
        || !change.removed_ids.is_empty()
        || !change.ended_page_ids.is_empty()
        || change.clear_archived
    {
        return false;
    }
    for tab in change.upserted {
        let slot = cached.open.iter_mut().find(|open| open.id == tab.id);
        match slot {
            Some(slot) if !tab.is_private && slot.position.total_cmp(&tab.position).is_eq() => {
                *slot = tab;
            }
            _ => return false,
        }
    }
    cached.revision = change.revision;
    cached.selected_id = change.selected_id;
    cached.archived_count = change.archived_count;
    cached.can_reopen = change.can_reopen;
    true
}

fn commit_for(step: usize, ids: &[String]) -> NavigationCommit {
    let load = step / 2;
    let tab = load % ids.len();
    let titled = step % 2 == 1;
    NavigationCommit {
        tab_id: ids[tab].clone(),
        navigation_id: u64::try_from(load).unwrap() + 1,
        url: format!("https://news{}.example/story/{load}?from=front", load % 37),
        title: if titled {
            format!("Story {load} with a headline that keeps going")
        } else {
            String::new()
        },
        favicon_url: titled.then(|| format!("https://news{}.example/favicon.ico", load % 37)),
        transition: Transition::Link,
        can_go_back: load > 0,
        can_go_forward: false,
        committed_ms: 2_000_000_000 + i64::try_from(step).unwrap() * 250,
    }
}

async fn next_tabs_event(events: &EventStream) -> CoreEvent {
    loop {
        let event = events.next().await.unwrap();
        if matches!(event, CoreEvent::TabsChanged { .. }) {
            return event;
        }
    }
}

struct Samples {
    commit: Vec<Duration>,
    ios: Vec<Duration>,
    android: Vec<Duration>,
    allocations_commit: u64,
    allocations_ios: u64,
    allocations_android: u64,
}

fn percentile(samples: &[Duration], at: usize) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    sorted[(sorted.len() - 1) * at / 100]
}

fn micros(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e6
}

async fn measure(scale: &Scale) {
    let dir = tempfile::tempdir().unwrap();
    let core = open(dir.path(), scale).await;
    let tabs = core.tabs();
    let omnibox = core.omnibox();
    omnibox
        .suggest(
            "a".into(),
            ardia_mobile::SuggestOptions {
                limit: 8,
                now_ms: 2_000_000_000,
                current_tab_id: None,
                current_url: None,
                prevent_inline: false,
                remote: ardia_mobile::RemoteSuggestions {
                    queries: Vec::new(),
                    sites: Vec::new(),
                },
            },
            None,
        )
        .await
        .unwrap();
    let open = tabs.snapshot().open;
    let ids: Vec<String> = open
        .iter()
        .step_by((open.len() / BUSY_TABS).max(1))
        .take(BUSY_TABS)
        .map(|tab| tab.id.clone())
        .collect();
    let events = core.events();
    let mut ios = Client::default();
    let mut android = Client {
        lists_spaces: true,
        ..Client::default()
    };
    ios.sync(&tabs, tabs.revision(), None);
    android.sync(&tabs, tabs.revision(), None);
    for step in 0..WARMUP {
        tabs.commit_navigation(commit_for(step, &ids))
            .await
            .unwrap();
        let event = next_tabs_event(&events).await;
        ios.handle(&tabs, event.clone());
        android.handle(&tabs, event);
        drain(&events).await;
    }
    ios.bytes = 0;
    ios.full_reads = 0;
    android.bytes = 0;
    android.full_reads = 0;
    let mut samples = Samples {
        commit: Vec::with_capacity(COMMITS),
        ios: Vec::with_capacity(COMMITS),
        android: Vec::with_capacity(COMMITS),
        allocations_commit: 0,
        allocations_ios: 0,
        allocations_android: 0,
    };
    for step in WARMUP..WARMUP + COMMITS {
        let commit = commit_for(step, &ids);
        let before = allocations();
        let started = Instant::now();
        let outcome = tabs.commit_navigation(commit).await.unwrap();
        let event = next_tabs_event(&events).await;
        let committed = started.elapsed();
        let after_commit = allocations();
        assert!(outcome.tab_changed);
        let copy = event.clone();
        let before_ios = allocations();
        let started = Instant::now();
        ios.handle(&tabs, event);
        let ios_took = started.elapsed();
        let after_ios = allocations();
        let started = Instant::now();
        android.handle(&tabs, copy);
        let android_took = started.elapsed();
        let after_android = allocations();
        samples.commit.push(committed);
        samples.ios.push(committed + ios_took);
        samples.android.push(committed + android_took);
        samples.allocations_commit += after_commit - before;
        samples.allocations_ios += after_ios - before_ios;
        samples.allocations_android += after_android - after_ios;
        drain(&events).await;
    }
    assert_eq!(ios.cached.as_ref(), Some(&tabs.snapshot()));
    assert_eq!(android.cached.as_ref(), Some(&tabs.snapshot()));
    let per = |total: u64| total as f64 / COMMITS as f64;
    for (client, timings) in [
        ("commit", &samples.commit),
        ("ios", &samples.ios),
        ("android", &samples.android),
    ] {
        println!(
            "bench scale={} client={client} median_us={:.1} p10_us={:.1} p90_us={:.1}",
            scale.name,
            micros(percentile(timings, 50)),
            micros(percentile(timings, 10)),
            micros(percentile(timings, 90)),
        );
    }
    println!(
        "count scale={} commit_allocs={:.1} ios_allocs={:.1} android_allocs={:.1} ios_bytes={:.1} android_bytes={:.1} ios_full_reads={:.2} android_full_reads={:.2}",
        scale.name,
        per(samples.allocations_commit),
        per(samples.allocations_ios),
        per(samples.allocations_android),
        per(ios.bytes as u64),
        per(android.bytes as u64),
        per(ios.full_reads as u64),
        per(android.full_reads as u64),
    );
    core.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "@deevee47 until 2027-03-31: opt-in navigation commit timing measurement, cargo test --release -p ardia-mobile --test navigation_commit -- --ignored --nocapture"]
async fn bench_commit_navigation_to_a_current_client() {
    let only = std::env::var("NAVIGATION_BENCH_SCALE").ok();
    for scale in &SCALES {
        if only.as_deref().is_none_or(|name| name == scale.name) {
            measure(scale).await;
        }
    }
}
