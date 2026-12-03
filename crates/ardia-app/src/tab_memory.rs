use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use ardia_engine::EngineTabId;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, TabId};
use ardia_ui::host_data::{HostTopics, TabMemory};
use futures::future::Either;
use serde_json::Value;

use crate::coordinator::AppCoordinator;
use crate::tab_previews::PageStamp;

pub const FRESH_FOR: Duration = Duration::from_secs(120);
pub const READ_GAP: Duration = Duration::from_secs(5);
pub const READ_DEADLINE: Duration = Duration::from_secs(4);
const PARKED_PAGE_TITLES: [&str; 3] = [
    "Back/Forward Cached Page: ",
    "Back/Forward Cached Subframe: ",
    "Prerender: ",
];

pub fn parked_page(title: &str) -> bool {
    PARKED_PAGE_TITLES
        .iter()
        .any(|prefix| title.starts_with(prefix))
}

pub fn page_origin(url: &str) -> String {
    url::Url::parse(url).map_or_else(
        |_| "null".to_owned(),
        |url| url.origin().ascii_serialization(),
    )
}

pub fn memory_by_tab(
    tasks: &Value,
    sessions: &HashMap<i64, TabId>,
    footprint: impl Fn(i64) -> Option<u64>,
) -> Option<HashMap<TabId, u64>> {
    let rows = tasks
        .get("tasks")
        .and_then(Value::as_array)
        .or_else(|| tasks.as_array())?;
    let mut owners_by_pid: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for task in rows {
        if task["title"].as_str().is_some_and(parked_page) {
            continue;
        }
        let Some(pid) = task["pid"].as_i64().filter(|pid| *pid > 0) else {
            continue;
        };
        let owners = task["tabIds"].as_array().into_iter().flatten();
        let owners: BTreeSet<i64> = owners.filter_map(Value::as_i64).collect();
        if !owners.is_empty() {
            owners_by_pid.entry(pid).or_default().extend(owners);
        }
    }
    let mut by_tab: HashMap<TabId, u64> = HashMap::new();
    for (pid, owners) in &owners_by_pid {
        if !owners.iter().any(|owner| sessions.contains_key(owner)) {
            continue;
        }
        let Some(bytes) = footprint(*pid) else {
            continue;
        };
        let share = bytes / owners.len() as u64;
        for owner in owners {
            if let Some(tab) = sessions.get(owner) {
                let total = by_tab.entry(tab.clone()).or_default();
                *total = total.saturating_add(share);
            }
        }
    }
    Some(by_tab)
}

struct Reading {
    page: PageStamp,
    bytes: Option<u64>,
    lasts: Duration,
    at: Instant,
}

pub struct Found {
    pub tab: TabId,
    pub page: PageStamp,
    pub bytes: Option<u64>,
    pub settled: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Want {
    Nothing,
    ReadNow(u64),
    ReadAfter(Duration),
}

#[derive(Default)]
pub struct MemoryBook {
    readings: HashMap<TabId, Reading>,
    sessions: HashMap<EngineTabId, i64>,
    reading: Option<u64>,
    tickets: u64,
    last_started: Option<Instant>,
    scheduled: bool,
    wanted_while_reading: bool,
}

impl MemoryBook {
    pub fn current(
        &self,
        tab: &TabId,
        page: &PageStamp,
        now: Instant,
    ) -> Option<(Option<u64>, bool)> {
        let reading = self
            .readings
            .get(tab)
            .filter(|reading| reading.page == *page)?;
        let fresh = now
            .checked_duration_since(reading.at)
            .is_some_and(|age| age < reading.lasts);
        Some((reading.bytes, fresh))
    }

    pub fn want(&mut self, now: Instant) -> Want {
        if self.reading.is_some() {
            self.wanted_while_reading = true;
            return Want::Nothing;
        }
        if self.scheduled {
            return Want::Nothing;
        }
        let since = self
            .last_started
            .and_then(|at| now.checked_duration_since(at));
        match since {
            Some(since) if since < READ_GAP => {
                self.scheduled = true;
                Want::ReadAfter(READ_GAP - since)
            }
            _ => Want::ReadNow(self.start(now)),
        }
    }

    pub fn drop_schedule(&mut self) {
        self.scheduled = false;
    }

    fn start(&mut self, now: Instant) -> u64 {
        self.tickets += 1;
        self.reading = Some(self.tickets);
        self.last_started = Some(now);
        self.tickets
    }

    #[cfg(test)]
    pub fn has_reading_for(&self, tab: &TabId) -> bool {
        self.readings.contains_key(tab)
    }

    pub fn keep_tabs(&mut self, open: impl Fn(&TabId) -> bool) {
        self.readings.retain(|tab, _| open(tab));
    }

    pub fn take_reading(&mut self, tab: &TabId) -> bool {
        self.readings.remove(tab).is_some()
    }

    pub fn is_reading(&self, ticket: u64) -> bool {
        self.reading == Some(ticket)
    }

    pub fn finish(
        &mut self,
        ticket: u64,
        found: impl IntoIterator<Item = Found>,
        now: Instant,
    ) -> bool {
        if self.reading != Some(ticket) {
            return false;
        }
        self.reading = None;
        let mut changed = std::mem::take(&mut self.wanted_while_reading);
        for found in found {
            let lasts = if found.settled && found.bytes.is_some() {
                FRESH_FOR
            } else {
                READ_GAP
            };
            changed |= self
                .readings
                .get(&found.tab)
                .is_none_or(|before| before.bytes != found.bytes || before.page != found.page);
            self.readings.insert(
                found.tab,
                Reading {
                    page: found.page,
                    bytes: found.bytes,
                    lasts,
                    at: now,
                },
            );
        }
        changed
    }
}

struct Asked {
    page: PageStamp,
    engine_tab: EngineTabId,
    loading: bool,
}

fn shows_memory(state: &BrowserState, tab: &Tab) -> bool {
    cfg!(target_os = "macos")
        && tab.page.has_page()
        && !tab.profile_id.is_incognito()
        && !crate::tab_previews::ardia_page(&tab.url)
        && state
            .window(tab.window_id.as_str())
            .is_some_and(|window| window.kind != WindowKind::Incognito)
}

impl AppCoordinator {
    fn memory_page(&self, state: &BrowserState, tab: &Tab) -> Option<(PageStamp, EngineTabId)> {
        if !shows_memory(state, tab) || self.is_webkit_page(&tab.id) {
            return None;
        }
        let bridge = self.bridge.lock();
        if bridge.page_overlays.overlay(&tab.id).crashed {
            return None;
        }
        let engine_tab = bridge.tabs.by_left(&tab.id).copied()?;
        let page = bridge
            .tab_previews
            .stamp(tab, page_origin(&tab.url), Some(engine_tab));
        Some((page, engine_tab))
    }

    pub(crate) fn memory_of(&self, tab: &TabId) -> Option<TabMemory> {
        let state = self.store().snapshot();
        let (page, _) = self.memory_page(&state, state.tab(tab.as_str())?)?;
        let now = Instant::now();
        let (shown, want) = {
            let mut bridge = self.bridge.lock();
            match bridge.tab_memory.current(tab, &page, now) {
                Some((bytes, true)) => {
                    return Some(bytes.map_or(TabMemory::Unknown, TabMemory::Bytes));
                }
                Some((bytes, false)) => (
                    bytes.map_or(TabMemory::Unknown, TabMemory::Bytes),
                    bridge.tab_memory.want(now),
                ),
                None => (TabMemory::Measuring, bridge.tab_memory.want(now)),
            }
        };
        match want {
            Want::Nothing => {}
            Want::ReadNow(ticket) => self.post(move |me| me.read_tab_memory(ticket)),
            Want::ReadAfter(wait) => {
                let weak = self.weak();
                let scheduled =
                    crate::counted::schedule_under("tab-memory-read", wait, move || {
                        if let Some(me) = weak.upgrade() {
                            me.post(|me| {
                                me.bridge.lock().tab_memory.drop_schedule();
                                me.signal.emit(HostTopics::MEMORY);
                            });
                        }
                    });
                if !scheduled {
                    self.bridge.lock().tab_memory.drop_schedule();
                }
            }
        }
        Some(shown)
    }

    fn memory_asks(&self, state: &BrowserState) -> HashMap<TabId, Asked> {
        state
            .tabs
            .values()
            .filter_map(|tab| {
                let (page, engine_tab) = self.memory_page(state, tab)?;
                let asked = Asked {
                    page,
                    engine_tab,
                    loading: tab.live.loading,
                };
                Some((tab.id.clone(), asked))
            })
            .collect()
    }

    fn read_tab_memory(&self, ticket: u64) {
        let state = self.store().snapshot();
        let engine = self
            .engine()
            .filter(|_| state.settings.show_memory_usage_in_tab_hover_menu);
        let Some(engine) = engine else {
            self.bridge
                .lock()
                .tab_memory
                .finish(ticket, [], Instant::now());
            return;
        };
        ardia_telemetry::counts::count("tab_memory_reads");
        let asked = self.memory_asks(&state);
        let reply = Box::pin(engine.call_service("ac_tasks_list", "", "{}"));
        let deadline = crate::counted::sleep_under("tab-memory-deadline", READ_DEADLINE);
        let me = self.weak();
        self.spawn(async move {
            let tasks = match futures::future::select(reply, deadline).await {
                Either::Left((Ok(tasks), _)) => Some(tasks),
                _ => None,
            };
            if let Some(me) = me.upgrade() {
                me.tab_memory_answered(ticket, asked, tasks);
            }
        });
    }

    fn sessions_of(&self, asked: &HashMap<TabId, Asked>) -> HashMap<i64, TabId> {
        let Some(engine) = self.engine() else {
            return HashMap::new();
        };
        let known = std::mem::take(&mut self.bridge.lock().tab_memory.sessions);
        let mut kept = HashMap::with_capacity(asked.len());
        let mut sessions = HashMap::with_capacity(asked.len());
        for (tab, asked) in asked {
            let session = match known.get(&asked.engine_tab) {
                Some(session) => Some(*session),
                None => engine
                    .tab_info(asked.engine_tab)
                    .ok()
                    .map(|info| i64::from(info.tab_id)),
            };
            if let Some(session) = session {
                kept.insert(asked.engine_tab, session);
                sessions.insert(session, tab.clone());
            }
        }
        self.bridge.lock().tab_memory.sessions = kept;
        sessions
    }

    fn tab_memory_answered(&self, ticket: u64, asked: HashMap<TabId, Asked>, tasks: Option<Value>) {
        if !self.bridge.lock().tab_memory.is_reading(ticket) {
            return;
        }
        let measured = tasks.and_then(|tasks| {
            memory_by_tab(&tasks, &self.sessions_of(&asked), |pid| {
                i32::try_from(pid)
                    .ok()
                    .and_then(crate::child_cpu::footprint)
            })
        });
        if measured.is_none() {
            ardia_telemetry::counts::count("tab_memory_read_failures");
        }
        let state = self.store().snapshot();
        let unchanged: Vec<(TabId, Asked)> = asked
            .into_iter()
            .filter(|(tab, asked)| {
                state.tab(tab.as_str()).is_some_and(|listed| {
                    self.memory_page(&state, listed)
                        .is_some_and(|(page, engine_tab)| {
                            page == asked.page && engine_tab == asked.engine_tab
                        })
                })
            })
            .collect();
        let now = Instant::now();
        let mut bridge = self.bridge.lock();
        let book = &mut bridge.tab_memory;
        let found: Vec<Found> = unchanged
            .into_iter()
            .filter(|(tab, asked)| {
                measured.is_some()
                    || !book
                        .current(tab, &asked.page, now)
                        .is_some_and(|(_, fresh)| fresh)
            })
            .map(|(tab, asked)| Found {
                bytes: measured
                    .as_ref()
                    .and_then(|measured| measured.get(&tab).copied()),
                tab,
                page: asked.page,
                settled: !asked.loading,
            })
            .collect();
        let changed = book.finish(ticket, found, now);
        drop(bridge);
        if changed {
            self.signal.emit(HostTopics::MEMORY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::BrowserEngine as _;
    use serde_json::json;

    const MB: u64 = 1_048_576;

    fn sessions() -> HashMap<i64, TabId> {
        HashMap::from([
            (1, TabId::new("a")),
            (2, TabId::new("b")),
            (3, TabId::new("c")),
        ])
    }

    fn page(url: &str) -> PageStamp {
        let tab = Tab::new(
            TabId::new("t"),
            ardia_state::WindowId::new("w"),
            ardia_state::ProfileId::default_profile(),
            url,
            0,
        );
        crate::tab_previews::TabPreviews::default().stamp(
            &tab,
            page_origin(url),
            EngineTabId::from_raw(1),
        )
    }

    fn found(tab: &str, bytes: Option<u64>, settled: bool) -> Found {
        Found {
            tab: TabId::new(tab),
            page: page(&format!("https://{tab}.example/")),
            bytes,
            settled,
        }
    }

    #[test]
    fn a_shared_process_is_split_between_everyone_it_names_and_frames_add_to_their_tab() {
        let tasks = json!({"tasks": [
            {"id": 10.0, "pid": 100, "title": "Tab: A", "memory": 0.0, "tabIds": [1]},
            {"id": 11.0, "pid": 100, "title": "Tab: B", "memory": 0.0, "tabIds": [2]},
            {"id": 12.0, "pid": 100, "title": "Tab: C", "memory": 0.0, "tabIds": [3, 3]},
            {"id": 13.0, "pid": 100, "title": "Tab: in another profile", "memory": 0.0, "tabIds": [77]},
            {"id": 14.0, "pid": 200, "title": "Subframe: https://ads.example/", "memory": 0.0, "tabIds": [1]},
            {"id": 15.0, "pid": 300, "title": "GPU Process", "memory": 0.0, "tabIds": []},
            {"id": 16.0, "pid": 400, "title": "Tab: not asked", "memory": 0.0, "tabIds": [88]},
        ]});
        let footprint = |pid: i64| match pid {
            100 => Some(120 * MB),
            200 => Some(40 * MB),
            300 => Some(500 * MB),
            400 => panic!("a process naming no asked tab is never read"),
            _ => None,
        };
        let found = memory_by_tab(&tasks, &sessions(), footprint).expect("a task list");
        assert_eq!(found[&TabId::new("a")], 70 * MB);
        assert_eq!(found[&TabId::new("b")], 30 * MB);
        assert_eq!(found[&TabId::new("c")], 30 * MB);
        assert_eq!(found.len(), 3);
    }

    #[test]
    fn cached_and_prerendered_pages_never_add_to_the_tab() {
        let tasks = json!([
            {"id": 1.0, "pid": 100, "title": "Tab: A", "tabIds": [1]},
            {"id": 2.0, "pid": 101, "title": "Back/Forward Cached Page: https://old.example/", "tabIds": [1]},
            {"id": 3.0, "pid": 102, "title": "Back/Forward Cached Subframe: https://ads.example/", "tabIds": [1]},
            {"id": 4.0, "pid": 103, "title": "Prerender: https://next.example/", "tabIds": [1]},
        ]);
        let found = memory_by_tab(&tasks, &sessions(), |_| Some(22 * MB)).expect("a task list");
        assert_eq!(found[&TabId::new("a")], 22 * MB);
        assert!(!parked_page("Tab: Prerender: a page about prerendering"));
    }

    #[test]
    fn rows_without_a_process_or_a_tab_and_unreadable_processes_count_for_nothing() {
        let tasks = json!({"tasks": [
            {"id": 1.0, "pid": 0, "tabIds": [1]},
            {"id": 2.0, "tabIds": [1]},
            {"id": 3.0, "pid": -4, "tabIds": [1]},
            {"id": 4.0, "pid": 101, "tabIds": ["2", null]},
            {"id": 5.0, "pid": 102, "tabIds": [3]},
            {"id": 6.0, "pid": 103, "tabIds": [3]},
            "not a task",
        ]});
        let footprint = |pid: i64| (pid == 103).then_some(8);
        let found = memory_by_tab(&tasks, &sessions(), footprint).expect("a task list");
        assert_eq!(found.len(), 1);
        assert_eq!(found[&TabId::new("c")], 8);
        assert!(memory_by_tab(&json!({"error": "busy"}), &sessions(), |_| Some(1)).is_none());
        assert!(memory_by_tab(&json!(null), &sessions(), |_| Some(1)).is_none());
        assert!(memory_by_tab(&json!({"tasks": []}), &sessions(), |_| Some(1)).is_some());
    }

    #[test]
    fn an_origin_is_the_scheme_host_and_port_and_opaque_pages_share_one() {
        assert_eq!(
            page_origin("https://a.example:8080/x?q=1#top"),
            "https://a.example:8080"
        );
        assert_eq!(page_origin("https://a.example?q"), "https://a.example");
        assert_eq!(page_origin("data:text/html,a very long page"), "null");
        assert_eq!(page_origin("about:blank"), "null");
        assert_eq!(page_origin("not a url"), "null");
    }

    #[test]
    fn one_read_at_a_time_and_never_two_within_the_gap() {
        let start = Instant::now();
        let mut book = MemoryBook::default();
        let Want::ReadNow(first) = book.want(start) else {
            panic!("a first read starts at once")
        };
        assert_eq!(book.want(start), Want::Nothing, "one read at a time");
        book.finish(first, [], start + Duration::from_secs(1));
        assert!(!book.is_reading(first));
        assert_eq!(
            book.want(start + Duration::from_secs(2)),
            Want::ReadAfter(READ_GAP - Duration::from_secs(2))
        );
        assert_eq!(
            book.want(start + Duration::from_secs(3)),
            Want::Nothing,
            "one timer"
        );
        book.drop_schedule();
        let Want::ReadNow(second) = book.want(start + READ_GAP) else {
            panic!("once the timer clears, a card that still wants a figure reads")
        };
        assert_ne!(first, second);
        assert!(book.is_reading(second));
    }

    #[test]
    fn a_late_answer_never_lands_over_a_newer_read() {
        let start = Instant::now();
        let mut book = MemoryBook::default();
        let Want::ReadNow(first) = book.want(start) else {
            panic!("starts")
        };
        book.finish(first, [], start);
        let Want::ReadNow(second) = book.want(start + READ_GAP) else {
            panic!("starts")
        };
        assert!(!book.finish(first, [found("a", Some(5), true)], start + READ_GAP));
        assert!(book.is_reading(second));
        assert_eq!(
            book.current(
                &TabId::new("a"),
                &page("https://a.example/"),
                start + READ_GAP
            ),
            None
        );
    }

    #[test]
    fn a_settled_figure_lasts_two_minutes_and_a_mid_load_or_unknown_one_only_the_gap() {
        let start = Instant::now();
        let mut book = MemoryBook::default();
        let Want::ReadNow(ticket) = book.want(start) else {
            panic!("starts")
        };
        let readings = [
            found("a", Some(7), true),
            found("b", Some(3), false),
            found("c", None, true),
        ];
        assert!(book.finish(ticket, readings, start), "new figures redraw");
        let at = |book: &MemoryBook, tab: &str, when| {
            book.current(
                &TabId::new(tab),
                &page(&format!("https://{tab}.example/")),
                when,
            )
        };
        assert_eq!(at(&book, "a", start + READ_GAP), Some((Some(7), true)));
        assert_eq!(
            at(&book, "b", start + READ_GAP),
            Some((Some(3), false)),
            "kept on screen while read again"
        );
        assert_eq!(at(&book, "c", start + READ_GAP), Some((None, false)));
        assert_eq!(at(&book, "a", start + FRESH_FOR), Some((Some(7), false)));
        assert_eq!(
            book.current(&TabId::new("a"), &page("https://other.example/"), start),
            None,
            "another site is another page"
        );
        let Want::ReadNow(same) = book.want(start + READ_GAP) else {
            panic!("starts")
        };
        let again = [
            found("a", Some(7), true),
            found("b", Some(3), false),
            found("c", None, true),
        ];
        assert!(
            !book.finish(same, again, start + READ_GAP),
            "the same figures don't redraw"
        );
        let Want::ReadNow(asked) = book.want(start + READ_GAP * 3) else {
            panic!("starts")
        };
        assert_eq!(book.want(start + READ_GAP * 3), Want::Nothing);
        assert!(
            book.finish(asked, [], start + READ_GAP * 3),
            "a card that asked during the read is told to ask again"
        );
        book.keep_tabs(|tab| tab.as_str() == "b");
        assert_eq!(
            at(&book, "a", start + READ_GAP * 3),
            None,
            "a closed tab's figure is dropped"
        );
    }

    fn world_with_memory_row(
        on: bool,
    ) -> (
        crate::tab_lifecycle::tests::World,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let world = crate::tab_lifecycle::tests::World::new(2);
        world
            .app
            .dispatch_quietly(ardia_state::Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new()
                    .set("showMemoryUsageInTabHoverMenu", on),
                from_sync: false,
            });
        let sessions: Vec<i64> = world
            .hidden
            .iter()
            .map(|tab| {
                i64::from(
                    world
                        .engine
                        .tab_info(world.engine_tab(tab))
                        .expect("tab info")
                        .tab_id,
                )
            })
            .collect();
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let counted = std::sync::Arc::clone(&calls);
        world
            .engine
            .set_service_handler("ac_tasks_list", move |_, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok(json!({ "tasks": [
                { "pid": 4_000_001, "title": "Tab: one", "tabIds": [sessions[0]] },
                { "pid": 4_000_002, "title": "Tab: two", "tabIds": [sessions[1]] },
            ] }))
            });
        (world, calls)
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn off_macos_no_tab_has_a_memory_line_and_nothing_is_read() {
        use std::sync::atomic::Ordering;
        let (world, calls) = world_with_memory_row(true);
        assert_eq!(world.app.memory_of(&world.hidden[0]), None);
        world.pump();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn one_read_serves_every_card_and_a_figure_never_comes_from_another_process() {
        use std::sync::atomic::Ordering;
        let (world, calls) = world_with_memory_row(true);
        let (first, second) = (world.hidden[0].clone(), world.hidden[1].clone());
        assert_eq!(world.app.memory_of(&first), Some(TabMemory::Measuring));
        world.pump();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            world.app.memory_of(&first),
            Some(TabMemory::Unknown),
            "a pid that isn't this app's own child is never read"
        );
        assert_eq!(world.app.memory_of(&second), Some(TabMemory::Unknown));
        world.pump();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "one read served both cards"
        );
        world.app.bridge.lock().tabs.remove_left(&first);
        assert_eq!(
            world.app.memory_of(&first),
            None,
            "a tab with no engine page has no line"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn with_the_row_off_a_queued_read_asks_the_engine_for_nothing() {
        use std::sync::atomic::Ordering;
        let (world, calls) = world_with_memory_row(false);
        assert_eq!(
            world.app.memory_of(&world.hidden[0]),
            Some(TabMemory::Measuring)
        );
        world.pump();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(!world.app.bridge.lock().tab_memory.is_reading(1));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_lost_renderer_ends_the_figure_through_the_event_pump() {
        let (world, _) = world_with_memory_row(true);
        let tab = world.hidden[0].clone();
        assert_eq!(world.app.memory_of(&tab), Some(TabMemory::Measuring));
        world.pump();
        assert_eq!(world.app.memory_of(&tab), Some(TabMemory::Unknown));
        let heard = std::sync::Arc::new(parking_lot::Mutex::new(HostTopics::NONE));
        let hears = std::sync::Arc::clone(&heard);
        let _listening = world
            .app
            .signal
            .subscribe(HostTopics::MEMORY, move |topics| *hears.lock() |= topics);
        world.engine.emit(ardia_engine::EngineEvent::RendererGone {
            tab: world.engine_tab(&tab),
            status: "crashed".to_owned(),
            code: 1,
        });
        world.pump();
        assert!(
            heard.lock().contains(HostTopics::MEMORY),
            "an open card is told"
        );
        assert_eq!(world.app.memory_of(&tab), None, "a crashed tab has no line");
    }
}
