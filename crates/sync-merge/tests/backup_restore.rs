use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use serde_json::{Value, json};
use sync_merge::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, Listing, ScopeOptions, ScopeState,
    SyncScopeArgs, Transport, TransportError, compact, restore_saved, sync_scope,
};
use sync_merge::{Clock, IndexMap, IndexSet, Millis, canonical, format_hlc};

const SCOPE: &str = "p:personal";

struct Entry {
    payload: String,
    hidden_from: HashSet<String>,
}

#[derive(Default)]
struct Folder {
    files: RefCell<IndexMap<String, Entry>>,
    next: Cell<u32>,
}

impl Folder {
    fn ids(&self) -> Vec<String> {
        self.files.borrow().keys().cloned().collect()
    }

    fn hide(&self, id: &str, from: &str, hidden: bool) {
        let mut files = self.files.borrow_mut();
        let entry = files.get_mut(id).unwrap();
        if hidden {
            entry.hidden_from.insert(from.to_owned());
        } else {
            entry.hidden_from.remove(from);
        }
    }
}

struct View<'a> {
    folder: &'a Folder,
    device: &'a str,
}

impl Transport for View<'_> {
    fn write(&self, _scope: &str, payload: &str) -> Result<String, TransportError> {
        self.folder.next.set(self.folder.next.get() + 1);
        let id = format!("f{:04}", self.folder.next.get());
        self.folder.files.borrow_mut().insert(
            id.clone(),
            Entry {
                payload: payload.to_owned(),
                hidden_from: HashSet::new(),
            },
        );
        Ok(id)
    }

    fn read(&self, _scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        let mut listing = Listing::default();
        for (id, entry) in self.folder.files.borrow().iter() {
            listing.present.push(id.clone());
            if known.contains(id) {
                continue;
            }
            if entry.hidden_from.contains(self.device) {
                listing.pending.push(id.clone());
            } else {
                listing.files.push((id.clone(), entry.payload.clone()));
            }
        }
        Ok(listing)
    }

    fn remove(&self, _scope: &str, ids: &[String]) -> Result<(), TransportError> {
        let mut files = self.folder.files.borrow_mut();
        for id in ids {
            files.shift_remove(id);
        }
        Ok(())
    }
}

type Bookmarks = Rc<RefCell<IndexMap<String, Value>>>;

struct BookmarkAdapter {
    data: Bookmarks,
}

impl Adapter for BookmarkAdapter {
    fn prefix(&self) -> &str {
        "bm:"
    }

    fn extract(&mut self, _cx: &ExtractContext) -> Option<Extraction> {
        Some(Extraction::of(self.data.borrow().clone()))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        let mut data = self.data.borrow_mut();
        for key in changed {
            match visible.get(key) {
                Some(value) => {
                    data.insert(key.clone(), value.clone());
                }
                None => {
                    data.shift_remove(key);
                }
            }
        }
        true
    }
}

struct Device {
    id: &'static str,
    bookmarks: Bookmarks,
    state: ScopeState,
    clock: Clock,
    now: Rc<Cell<Millis>>,
}

struct Backup {
    bookmarks: IndexMap<String, Value>,
    saved_state: Value,
    clock: String,
}

impl Backup {
    fn with_unsent(mut self, device: &str, key: &str, title: &str, h: String) -> Backup {
        let value = json!({ "t": title });
        let seq = self.saved_state["seq"].as_u64().unwrap_or(0);
        self.saved_state["outbox"] = json!([{ "k": key, "h": h, "v": value }]);
        self.saved_state["records"][key] = json!({ "h": h, "v": value, "o": [device, seq + 1] });
        self.saved_state["base"][key] = json!(canonical(&value));
        self.bookmarks.insert(key.to_owned(), value);
        self
    }
}

impl Device {
    fn with_time(id: &'static str, time: std::sync::Arc<std::sync::atomic::AtomicI64>) -> Device {
        let start = time.load(std::sync::atomic::Ordering::Relaxed);
        let clock = Clock::with_clock(
            id,
            None,
            std::sync::Arc::new(move || time.load(std::sync::atomic::Ordering::Relaxed)),
        );
        Device {
            id,
            bookmarks: Rc::default(),
            state: ScopeState::default(),
            clock,
            now: Rc::new(Cell::new(start)),
        }
    }

    fn add(&self, key: &str, title: &str) {
        self.bookmarks
            .borrow_mut()
            .insert(key.to_owned(), json!({ "t": title }));
    }

    fn has(&self, key: &str) -> bool {
        self.bookmarks.borrow().contains_key(key)
    }

    fn title(&self, key: &str) -> Value {
        self.bookmarks.borrow()[key]["t"].clone()
    }

    fn write_hidden_from(
        &mut self,
        other: &str,
        key: &str,
        folder: &Folder,
        now: Millis,
    ) -> String {
        self.add(key, key);
        self.sync(folder, now);
        let id = folder.ids().last().cloned().unwrap();
        folder.hide(&id, other, true);
        id
    }

    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.bookmarks.borrow().keys().cloned().collect();
        keys.sort();
        keys
    }

    fn backup(&self) -> Backup {
        Backup {
            bookmarks: self.bookmarks.borrow().clone(),
            saved_state: self.state.to_value(),
            clock: self.clock.last(),
        }
    }

    fn restore_from_value(
        &mut self,
        backup: &Backup,
        time: std::sync::Arc<std::sync::atomic::AtomicI64>,
    ) {
        *self.bookmarks.borrow_mut() = backup.bookmarks.clone();
        self.state = ScopeState::from_value(&backup.saved_state).unwrap();
        self.clock = Clock::with_clock(
            self.id,
            Some(&backup.clock),
            std::sync::Arc::new(move || time.load(std::sync::atomic::Ordering::Relaxed)),
        );
    }

    fn restore_via_restore_saved(
        &mut self,
        backup: &Backup,
        time: std::sync::Arc<std::sync::atomic::AtomicI64>,
    ) {
        *self.bookmarks.borrow_mut() = backup.bookmarks.clone();
        let parsed = ScopeState::from_value(&backup.saved_state).unwrap();
        let head = std::sync::Arc::new(IndexMap::from([(SCOPE.to_owned(), parsed)]));
        let mut live = IndexMap::new();
        restore_saved(&mut live, (*head).clone());
        self.state = live.shift_remove(SCOPE).unwrap();
        self.clock = Clock::with_clock(
            self.id,
            Some(&backup.clock),
            std::sync::Arc::new(move || time.load(std::sync::atomic::Ordering::Relaxed)),
        );
    }

    fn sync(&mut self, folder: &Folder, now: Millis) {
        self.cycle(folder, now, false);
    }

    fn sync_with_compaction_due(&mut self, folder: &Folder, now: Millis) {
        self.cycle(folder, now, true);
    }

    fn cycle(&mut self, folder: &Folder, now: Millis, compaction_due: bool) {
        self.now.set(now);
        let view = View {
            folder,
            device: self.id,
        };
        let mut adapters: Vec<Box<dyn Adapter>> = vec![Box::new(BookmarkAdapter {
            data: self.bookmarks.clone(),
        })];
        let mut options = ScopeOptions {
            prune_grace: 0,
            through_sleep: &|| now,
            ..ScopeOptions::default()
        };
        if compaction_due {
            options.compact_interval = 0;
            options.compact_after_files = 0;
            options.compact_after_logs = 1;
            options.snapshot_turn = 0;
        }
        sync_scope(SyncScopeArgs {
            scope: SCOPE,
            state: &mut self.state,
            transport: &view,
            adapters: &mut adapters,
            clock: &mut self.clock,
            device: self.id,
            now: &|| now,
            options,
        })
        .unwrap();
    }

    fn force_compact(&mut self, folder: &Folder, now: Millis) {
        let view = View {
            folder,
            device: self.id,
        };
        let mut options = ScopeOptions {
            prune_grace: 0,
            through_sleep: &|| now,
            ..ScopeOptions::default()
        };
        let wrote = compact(
            &mut self.state,
            &view,
            SCOPE,
            self.id,
            now,
            &mut options,
            true,
        )
        .unwrap();
        assert!(wrote);
    }
}

fn clock_source(start: Millis) -> std::sync::Arc<std::sync::atomic::AtomicI64> {
    std::sync::Arc::new(std::sync::atomic::AtomicI64::new(start))
}

fn step(time: &std::sync::atomic::AtomicI64) -> Millis {
    advance(time, 1_000)
}

fn advance(time: &std::sync::atomic::AtomicI64, by: Millis) -> Millis {
    time.fetch_add(by, std::sync::atomic::Ordering::Relaxed) + by
}

#[test]
fn restored_backup_delivers_all_post_restore_bookmarks_and_recovers_pre_restore_ones() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    for i in 0..20 {
        a.add(&format!("bm:init-{i:02}"), &format!("Initial {i}"));
    }
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));
    assert_eq!(b.keys().len(), 20);

    let backup = a.backup();

    for i in 1..=3 {
        a.add(&format!("bm:pre-{i}"), &format!("Pre {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));
    assert_eq!(b.keys().len(), 23);

    a.restore_from_value(&backup, time.clone());
    a.sync(&folder, step(&time));

    for i in 1..=8 {
        a.add(&format!("bm:post-{i}"), &format!("Post {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    assert_eq!(a.keys().len(), 31, "A keeps every bookmark");
    assert_eq!(
        b.keys(),
        a.keys(),
        "B must receive all 8 post-restore bookmarks from A"
    );
}

#[test]
fn restored_backup_with_startup_edit_recovers_first_pre_restore_batch_and_sends_all_new_edits() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    for i in 0..20 {
        a.add(&format!("bm:init-{i:02}"), &format!("Initial {i}"));
    }
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    for i in 1..=3 {
        a.add(&format!("bm:pre-{i}"), &format!("Pre {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    a.restore_from_value(&backup, time.clone());
    a.add("bm:startup", "Startup edit before first pull");
    a.sync(&folder, step(&time));

    for i in 1..=8 {
        a.add(&format!("bm:post-{i}"), &format!("Post {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    assert!(
        a.has("bm:pre-1"),
        "A must recover the first pre-restore bookmark"
    );
    assert!(b.has("bm:startup"), "B must receive A's startup edit");
    assert_eq!(a.keys().len(), 32);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn restored_backup_after_compaction_snapshot_advances_seq_past_snapshot_vv() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init-0", "Initial");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    for i in 1..=3 {
        a.add(&format!("bm:pre-{i}"), &format!("Pre {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));
    b.force_compact(&folder, step(&time));
    assert_eq!(folder.ids().len(), 1);

    a.restore_from_value(&backup, time.clone());
    a.add("bm:startup", "Startup edit");
    a.sync(&folder, step(&time));

    for i in 1..=4 {
        a.add(&format!("bm:post-{i}"), &format!("Post {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    assert_eq!(a.keys().len(), 9);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn restored_backup_waits_for_pending_pre_restore_log_before_publishing() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init-0", "Initial");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    a.add("bm:pre-1", "Pre 1");
    a.sync(&folder, step(&time));
    let first_pre = folder.ids().last().cloned().unwrap();
    a.add("bm:pre-2", "Pre 2");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    a.restore_from_value(&backup, time.clone());
    folder.hide(&first_pre, "dev-a", true);
    a.add("bm:startup", "Startup edit while pre-1 is pending");
    a.sync(&folder, step(&time));

    folder.hide(&first_pre, "dev-a", false);
    a.sync(&folder, step(&time));

    a.add("bm:post-1", "Post 1");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert!(a.has("bm:pre-1"));
    assert!(a.has("bm:pre-2"));
    assert_eq!(a.keys().len(), 5);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn restored_backup_via_restore_saved_recovers_and_delivers_all_edits() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init-0", "Initial");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    for i in 1..=3 {
        a.add(&format!("bm:pre-{i}"), &format!("Pre {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    a.restore_via_restore_saved(&backup, time.clone());
    a.add("bm:startup", "Startup");
    a.sync(&folder, step(&time));

    for i in 1..=3 {
        a.add(&format!("bm:post-{i}"), &format!("Post {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    assert!(a.has("bm:pre-1"));
    assert_eq!(a.keys().len(), 8);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn saved_state_whose_vv_is_already_ahead_of_seq_heals_before_sending() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    for i in 1..=4 {
        a.add(&format!("bm:init-{i}"), &format!("Init {i}"));
        a.sync(&folder, step(&time));
    }
    b.sync(&folder, step(&time));

    let mut damaged = a.state.to_value();
    damaged["seq"] = json!(1);
    a.state = ScopeState::from_value(&damaged).unwrap();

    a.add("bm:after-upgrade", "After upgrade");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert!(b.has("bm:after-upgrade"));
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn restored_backup_with_out_of_order_gap_in_extra_never_reuses_gap_or_later_seq() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init-0", "Initial");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    a.add("bm:pre-1", "Pre 1");
    a.sync(&folder, step(&time));
    let first_pre = folder.ids().last().cloned().unwrap();
    a.add("bm:pre-2", "Pre 2");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    a.restore_from_value(&backup, time.clone());
    folder.hide(&first_pre, "dev-a", true);
    a.sync(&folder, step(&time));
    assert_eq!(a.state.extra.get("dev-a"), Some(&vec![3]));
    assert!(a.state.seq >= 3);

    folder.hide(&first_pre, "dev-a", false);
    a.add("bm:post-1", "Post 1");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert!(a.state.extra.is_empty());
    assert_eq!(a.keys().len(), 4);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn exhaustive_backup_restore_matrix_converges_without_losing_edits() {
    for pre_edits in 0..=3usize {
        for compact_before_restore in [false, true] {
            for startup_edit in [false, true] {
                for pending_first_cycle in [false, true] {
                    let time = clock_source(1_790_000_000_000);
                    let folder = Folder::default();
                    let mut a = Device::with_time("dev-a", time.clone());
                    let mut b = Device::with_time("dev-b", time.clone());

                    a.add("bm:init", "Init");
                    a.sync(&folder, step(&time));
                    b.sync(&folder, step(&time));

                    let backup = a.backup();
                    let mut added_after_backup = Vec::new();
                    for i in 0..pre_edits {
                        a.add(&format!("bm:pre-{i}"), &format!("Pre {i}"));
                        a.sync(&folder, step(&time));
                        added_after_backup.push(folder.ids().last().cloned().unwrap());
                    }
                    b.sync(&folder, step(&time));
                    if compact_before_restore {
                        b.force_compact(&folder, step(&time));
                    }

                    a.restore_from_value(&backup, time.clone());
                    let hidden = if pending_first_cycle {
                        let target = if compact_before_restore {
                            folder.ids().last().cloned()
                        } else {
                            added_after_backup.first().cloned()
                        };
                        if let Some(id) = target.as_deref() {
                            folder.hide(id, "dev-a", true);
                        }
                        target
                    } else {
                        None
                    };
                    if startup_edit {
                        a.add("bm:startup", "Startup");
                    }
                    a.sync(&folder, step(&time));
                    if let Some(id) = hidden.as_deref() {
                        folder.hide(id, "dev-a", false);
                        a.sync(&folder, step(&time));
                    }
                    for i in 0..3 {
                        a.add(&format!("bm:post-{i}"), &format!("Post {i}"));
                        a.sync(&folder, step(&time));
                    }
                    b.sync(&folder, step(&time));

                    let expected = 1 + pre_edits + usize::from(startup_edit) + 3;
                    let label = format!(
                        "pre={pre_edits} compact={compact_before_restore} startup={startup_edit} pending={pending_first_cycle}"
                    );
                    assert_eq!(a.keys().len(), expected, "{label}");
                    assert_eq!(b.keys(), a.keys(), "{label}");
                }
            }
        }
    }
}

#[test]
fn edit_made_while_restored_device_waits_loses_to_a_newer_edit_from_another_device() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:k", "First");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();

    a.add("bm:pre-1", "Pre 1");
    a.sync(&folder, step(&time));
    let pre = folder.ids().last().cloned().unwrap();
    b.sync(&folder, step(&time));

    a.restore_from_value(&backup, time.clone());
    folder.hide(&pre, "dev-a", true);
    a.add("bm:k", "A's earlier edit");
    a.sync(&folder, step(&time));

    b.add("bm:k", "B's later edit");
    b.sync(&folder, step(&time));

    folder.hide(&pre, "dev-a", false);
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert_eq!(a.title("bm:k"), json!("B's later edit"));
    assert_eq!(b.title("bm:k"), json!("B's later edit"));
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn restored_device_stops_waiting_a_minute_after_it_began_while_new_files_keep_arriving() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init", "Init");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let backup = a.backup();
    a.restore_from_value(&backup, time.clone());
    a.add("bm:startup", "Startup");

    let mut hidden = b.write_hidden_from("dev-a", "bm:b-0", &folder, step(&time));
    a.sync(&folder, step(&time));
    for i in 1..=2 {
        let now = advance(&time, 30_001);
        let arrived = hidden;
        hidden = b.write_hidden_from("dev-a", &format!("bm:b-{i}"), &folder, now);
        folder.hide(&arrived, "dev-a", false);
        a.sync(&folder, now);
    }
    b.sync(&folder, step(&time));

    assert!(b.has("bm:startup"));
}

#[test]
fn restored_device_does_not_compact_while_it_waits_so_a_queued_edit_never_takes_a_pending_seq() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init", "Init");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let queued_at = format_hlc(step(&time), 0, "dev-a");
    let backup = a
        .backup()
        .with_unsent("dev-a", "bm:queued", "Queued", queued_at);

    a.add("bm:pre-1", "Pre 1");
    a.sync(&folder, step(&time));
    a.add("bm:pre-2", "Pre 2");
    a.sync(&folder, step(&time));
    let second_pre = folder.ids().last().cloned().unwrap();
    b.sync(&folder, step(&time));

    a.restore_from_value(&backup, time.clone());
    folder.hide(&second_pre, "dev-a", true);
    a.sync_with_compaction_due(&folder, step(&time));

    folder.hide(&second_pre, "dev-a", false);
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert!(a.has("bm:pre-2"));
    assert!(b.has("bm:queued"));
    assert_eq!(a.keys().len(), 4);
    assert_eq!(b.keys(), a.keys());
}

#[test]
fn scope_reloaded_after_a_stale_commit_pulls_before_reusing_a_published_seq() {
    let time = clock_source(1_790_000_000_000);
    let folder = Folder::default();
    let mut a = Device::with_time("dev-a", time.clone());
    let mut b = Device::with_time("dev-b", time.clone());

    a.add("bm:init", "Init");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let head = a.state.clone();
    a.add("bm:x", "X");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    let mut live = IndexMap::from([(SCOPE.to_owned(), std::mem::take(&mut a.state))]);
    restore_saved(&mut live, IndexMap::from([(SCOPE.to_owned(), head)]));
    a.state = live.shift_remove(SCOPE).unwrap();

    a.add("bm:y", "Y");
    a.sync(&folder, step(&time));
    b.sync(&folder, step(&time));

    assert!(b.has("bm:y"));
    assert_eq!(b.keys(), a.keys());
}
