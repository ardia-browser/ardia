use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};

use browsing::history::DAY_MS;
use browsing::history_index::{
    FullTextHit, HitKind, IndexRules, IndexStats, KEEP_FOREVER, PageText, ParsedQuery,
    parse_full_text_query,
};
use rusqlite::Connection;
use storage::full_text::{
    BoundedQueue, Change, Deletions, FullTextStore, FullTextWorker, IndexDocument, IndexPolicy,
    OwnedIndexDocument, Purge, PurgeFence, SearchRequest, UpsertOutcome, cleanup_wait,
    next_cleanup,
};

const NOW: i64 = 600 * DAY_MS;

fn test_key(seed: u8) -> [u8; 32] {
    std::array::from_fn(|i| seed.wrapping_add(i as u8).wrapping_mul(37))
}

fn policy(days: u32, allow: &[&str], block: &[&str]) -> IndexPolicy {
    let owned = |rules: &[&str]| rules.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>();
    IndexPolicy {
        retention_days: days,
        rules: Arc::new(IndexRules::compile(&owned(allow), &owned(block))),
    }
}

fn page(url: &str, body: &str, visited_ms: i64) -> OwnedIndexDocument {
    OwnedIndexDocument {
        profile: "default".to_owned(),
        url: url.to_owned(),
        source: None,
        title: "Title".to_owned(),
        text: PageText::plain(body),
        visited_ms,
        keep_earlier: false,
    }
}

fn item(url: &str, source: &str, body: &str) -> OwnedIndexDocument {
    OwnedIndexDocument {
        source: Some(source.to_owned()),
        ..page(url, body, NOW)
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    store: FullTextStore,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    let store = FullTextStore::open(&path, &test_key(1)).unwrap();
    Fixture {
        _dir: dir,
        path,
        store,
    }
}

impl Fixture {
    fn add(&mut self, doc: &OwnedIndexDocument) -> UpsertOutcome {
        self.store
            .upsert(&doc.borrowed(), &IndexPolicy::default(), NOW)
            .unwrap()
    }

    fn find_with(&self, query: &str, policy: &IndexPolicy) -> Vec<FullTextHit> {
        let query = parse_full_text_query(query);
        self.store
            .search("default", &query, 50, policy, NOW, &|| false)
            .unwrap()
    }

    fn urls(&self, query: &str) -> Vec<String> {
        self.find_with(query, &IndexPolicy::default())
            .into_iter()
            .map(|hit| hit.url)
            .collect()
    }
}

fn worker(path: &std::path::Path, policy: IndexPolicy) -> (FullTextWorker, Arc<AtomicI64>) {
    let clock = Arc::new(AtomicI64::new(NOW));
    let read = Arc::clone(&clock);
    let worker = FullTextWorker::spawn(
        path.to_path_buf(),
        &test_key(4),
        128,
        policy,
        Arc::new(move || read.load(Ordering::SeqCst)),
        Arc::new(|_| {}),
    )
    .unwrap();
    (worker, clock)
}

fn ask(worker: &FullTextWorker, query: &str) -> Receiver<storage::error::Result<Vec<FullTextHit>>> {
    let (tx, rx) = sync_channel(1);
    worker.search(
        SearchRequest {
            profile: "default".to_owned(),
            query: parse_full_text_query(query),
            limit: 50,
        },
        tx,
    );
    rx
}

fn hits(worker: &FullTextWorker, query: &str) -> usize {
    ask(worker, query).recv().unwrap().unwrap().len()
}

fn purge(worker: &FullTextWorker, what: Purge) -> usize {
    let (tx, rx) = sync_channel(1);
    worker.purge(what, tx);
    rx.recv().unwrap().unwrap()
}

fn stats(worker: &FullTextWorker) -> IndexStats {
    let (tx, rx) = sync_channel(1);
    worker.stats(tx);
    rx.recv().unwrap().unwrap()
}

#[test]
fn nothing_readable_reaches_the_disk() {
    let mut f = fixture();
    let secret = "https://secret.example.com/vault/notes";
    let mut doc = page(
        &format!("{secret}#section"),
        "SuperSecretNeedleToken inside the browsing archive",
        NOW,
    );
    doc.title = "Secret Quantum Blueprint".to_owned();
    doc.text.push(
        "LinkedHeadline",
        Some("https://linked-target.example/story"),
    );
    assert_eq!(f.add(&doc), UpsertOutcome::Indexed);
    doc.visited_ms = NOW + 5_000;
    assert_eq!(f.add(&doc), UpsertOutcome::Deduplicated);
    let mut raw = Vec::new();
    for suffix in ["", "-wal"] {
        let mut name = f.path.clone().into_os_string();
        name.push(suffix);
        raw.extend(std::fs::read(name).unwrap_or_default());
    }
    for forbidden in [
        "SuperSecretNeedleToken",
        "secret.example.com",
        "Quantum Blueprint",
        "browsing archive",
        "LinkedHeadline",
        "linked-target",
    ] {
        assert!(
            !raw.windows(forbidden.len())
                .any(|w| w.eq_ignore_ascii_case(forbidden.as_bytes())),
            "{forbidden} leaked"
        );
    }
    assert!(FullTextStore::open(&f.path, &test_key(99)).is_err());
    assert_eq!(f.urls("supersecret"), [secret]);
    let hit = &f.find_with("supersecret", &IndexPolicy::default())[0];
    assert!(hit.snippet.iter().any(|part| part.matched));
    assert_eq!(hit.visited_ms, NOW + 5_000);
}

#[test]
fn a_tampered_row_is_never_returned_and_the_next_cleanup_drops_it() {
    let mut f = fixture();
    f.add(&page("https://example.com/a", "authentic payload", NOW));
    f.add(&page("https://example.com/b", "authentic payload", NOW));
    let conn = Connection::open(&f.path).unwrap();
    for (table, column) in [("bodies", "sealed"), ("documents", "head")] {
        let mut blob: Vec<u8> = conn
            .query_row(
                &format!("SELECT {column} FROM {table} WHERE doc_id = 1"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 1;
        conn.execute(
            &format!("UPDATE {table} SET {column} = ?1 WHERE doc_id = 1"),
            [blob],
        )
        .unwrap();
        assert_eq!(f.urls("authentic"), ["https://example.com/b"]);
    }
    let refresh = policy(30, &[], &["nowhere.example"]);
    f.store.enforce(&refresh, NOW, &|| false).unwrap();
    assert_eq!(f.store.document_count().unwrap(), 1);
}

#[test]
fn scopes_exclusions_and_retention_select_the_right_pages() {
    let mut f = fixture();
    for (url, age) in [
        ("https://docs.example.com/guide/a", 2),
        ("https://docs.example.com/guide/b", 1),
        ("https://notexample.com/blog", 10),
    ] {
        f.add(&page(url, "Rust lifetime rules", NOW - age * DAY_MS));
    }
    assert_eq!(
        f.urls("url:https://docs.example.com/guide/a lifetime"),
        ["https://docs.example.com/guide/a"]
    );
    assert_eq!(
        f.urls("site:example.com lifetime"),
        [
            "https://docs.example.com/guide/b",
            "https://docs.example.com/guide/a"
        ]
    );
    assert_eq!(f.find_with("lifetime", &policy(7, &[], &[])).len(), 2);
    assert_eq!(
        f.find_with("lifetime", &policy(30, &[], &["example.com"]))
            .len(),
        1
    );
    assert_eq!(f.store.purge_site(None, "example.com").unwrap(), 2);
    assert_eq!(f.urls("lifetime"), ["https://notexample.com/blog"]);
    let forever = policy(KEEP_FOREVER, &[], &[]);
    assert_eq!(f.store.enforce(&forever, i64::MAX, &|| false).unwrap(), 0);
    assert_eq!(
        f.store
            .enforce(&policy(7, &[], &[]), NOW, &|| false)
            .unwrap(),
        1
    );
    assert_eq!(f.store.document_count().unwrap(), 0);
}

#[test]
fn a_feed_item_opens_its_own_permalink_and_remembers_where_it_was_seen() {
    let mut f = fixture();
    let (home, tweet) = ("https://x.com/home", "https://x.com/jane/status/123");
    assert_eq!(
        f.add(&item(tweet, home, "Jane @jane quantum chips are here")),
        UpsertOutcome::Indexed
    );
    assert_eq!(
        f.add(&item(tweet, home, "Jane @jane quantum chips are here")),
        UpsertOutcome::Deduplicated
    );
    let hit = f.find_with("quantum", &IndexPolicy::default()).remove(0);
    assert_eq!(hit.url, tweet);
    assert_eq!(hit.source_url.as_deref(), Some(home));
    assert_eq!(hit.kind, HitKind::Post);
    assert_eq!(f.urls(&format!("url:{home} quantum")), [tweet]);
    for blocked in ["x.com/home", "x.com/*/status/*"] {
        assert!(
            f.find_with("quantum", &policy(30, &[], &[blocked]))
                .is_empty()
        );
    }
    assert_eq!(
        f.add(&page(tweet, "The whole thread", NOW)),
        UpsertOutcome::Indexed
    );
    assert_eq!(
        f.add(&item(tweet, home, "Jane quantum")),
        UpsertOutcome::Skipped
    );
    assert!(f.urls("quantum").is_empty());
}

#[test]
fn text_inside_a_link_opens_that_link_unless_a_rule_refuses_it() {
    let mut f = fixture();
    let mut doc = page("https://blog.example/", "Weekly notes", NOW);
    doc.text
        .push("Quantum chips arrive", Some("https://news.example/chips"));
    f.add(&doc);
    let hit = f
        .find_with("quantum chips", &IndexPolicy::default())
        .remove(0);
    assert_eq!(hit.url, "https://news.example/chips");
    assert_eq!(hit.source_url.as_deref(), Some("https://blog.example/"));
    assert_eq!(hit.kind, HitKind::Link);
    assert_eq!(f.urls("weekly"), ["https://blog.example/"]);
    let blocked = f.find_with("quantum", &policy(30, &[], &["news.example"]));
    assert_eq!(blocked[0].url, "https://blog.example/");
}

#[test]
fn deleting_a_page_also_deletes_the_items_seen_on_it() {
    let mut f = fixture();
    f.add(&page("https://x.com/home", "timeline", NOW));
    f.add(&item(
        "https://x.com/a/status/1",
        "https://x.com/home",
        "timeline one",
    ));
    f.add(&item(
        "https://x.com/b/status/2",
        "https://x.com/list",
        "timeline two",
    ));
    let gone = ["https://x.com/home#top".to_owned()];
    assert_eq!(f.store.purge_urls("default", &gone, NOW + 1).unwrap(), 0);
    assert_eq!(f.store.purge_urls("default", &gone, i64::MIN).unwrap(), 2);
    assert_eq!(f.urls("timeline"), ["https://x.com/b/status/2"]);
}

#[test]
fn a_page_keeps_rows_that_scrolled_away_during_the_same_visit_only() {
    let mut f = fixture();
    let url = "https://chat.example/room";
    f.add(&page(url, "first message alpha", NOW));
    let mut later = page(url, "second message bravo", NOW + 1);
    later.keep_earlier = true;
    f.add(&later);
    assert_eq!(f.urls("alpha bravo"), [url]);
    f.add(&page(url, "a fresh visit", NOW + 2));
    assert!(f.urls("alpha").is_empty());
    assert_eq!(f.store.document_count().unwrap(), 1);
}

#[test]
fn results_come_newest_first_and_stop_when_the_caller_leaves() {
    let mut f = fixture();
    for i in 0..135 {
        f.add(&page(
            &format!("https://other.org/{i}"),
            "encryption noise",
            NOW - 1_000 + i,
        ));
    }
    f.add(&page(
        "https://deep.example/",
        "encrypted note",
        NOW - 10_000,
    ));
    assert_eq!(f.urls("encrypted"), ["https://deep.example/"]);
    assert_eq!(f.urls("encryption")[0], "https://other.org/134");
    let query: ParsedQuery = parse_full_text_query("encryption");
    let none = f
        .store
        .search("default", &query, 50, &IndexPolicy::default(), NOW, &|| {
            true
        })
        .unwrap();
    assert!(none.is_empty());
    let other = f
        .store
        .search("work", &query, 50, &IndexPolicy::default(), NOW, &|| false)
        .unwrap();
    assert!(other.is_empty());
}

#[test]
fn every_word_of_a_page_is_found_however_many_it_has() {
    let mut f = fixture();
    let mut words: Vec<String> = (0..15_000u32)
        .map(|n| {
            (0..6)
                .map(|at| char::from(b'a' + ((n >> (at * 3)) % 8) as u8 + at as u8))
                .collect()
        })
        .collect();
    words.push("zebramarker".to_owned());
    f.add(&page("https://words.example/", &words.join(" "), NOW));
    assert_eq!(f.urls("zebramarker"), ["https://words.example/"]);
    assert_eq!(f.urls("zebramarkets"), Vec::<String>::new());
}

#[test]
fn a_search_inside_one_page_stops_when_the_caller_leaves() {
    let mut f = fixture();
    for i in 0..600 {
        let url = format!("https://feed.example/post/{i}");
        f.add(&item(&url, "https://feed.example/home", "post words"));
    }
    let asked = std::cell::Cell::new(0);
    let query = parse_full_text_query("url:https://feed.example/home missing");
    let hits = f
        .store
        .search("default", &query, 50, &IndexPolicy::default(), NOW, &|| {
            asked.set(asked.get() + 1);
            asked.get() > 1
        });
    assert!(hits.unwrap().is_empty());
    assert_eq!(asked.get(), 2);
}

#[test]
fn the_queue_is_bounded_and_keeps_only_the_latest_capture_of_a_page() {
    let mut queue = BoundedQueue::new(4);
    for i in 0..10 {
        assert_eq!(queue.try_push(i), i < 4);
    }
    assert_eq!((queue.len(), queue.dropped()), (4, 6));
    let newer = page("https://a.example/#top", "b", NOW);
    assert!(newer.replaces(&page("https://a.example/", "a", NOW)));
    let mut delta = newer.clone();
    delta.keep_earlier = true;
    assert!(!delta.replaces(&newer));
}

#[test]
fn a_new_visit_never_takes_in_text_still_queued_from_the_last_one() {
    let dir = tempfile::tempdir().unwrap();
    let url = "https://chat.example/room";
    for _ in 0..40 {
        let (worker, _) = worker(&dir.path().join("visits.db"), IndexPolicy::default());
        let mut scrolled = page(url, "older visit bravo", NOW);
        scrolled.keep_earlier = true;
        let queued = vec![
            page(url, "older visit alpha", NOW),
            scrolled,
            page(url, "newer visit charlie", NOW + 1),
        ];
        assert!(worker.try_index_all(queued, &Deletions::default().since_now()));
        worker.flush();
        assert_eq!(hits(&worker, "charlie"), 1);
        assert_eq!(hits(&worker, "older"), 0);
        worker.wipe_and_stop().unwrap();
    }
}

#[test]
fn a_page_cannot_store_an_endless_or_disguised_title() {
    let mut f = fixture();
    let mut doc = page("https://loud.example/", "body words", NOW);
    doc.title = format!("\u{202e}Invoice {}", "A".repeat(5_000_000));
    f.add(&doc);
    let hit = f.find_with("body", &IndexPolicy::default()).remove(0);
    assert!(hit.title.starts_with("Invoice A") && hit.title.len() <= 4096);
    assert!(f.store.stats().unwrap().bytes < 1024 * 1024);
}

#[test]
fn the_worker_indexes_searches_purges_and_wipes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.db");
    let (worker, _) = worker(&path, IndexPolicy::default());
    for (url, body) in [
        ("https://ardia.dev/docs", "encrypted local search"),
        ("https://sub.bank.example/1", "encrypted statement"),
        ("https://news.example/1", "encrypted headlines"),
    ] {
        assert!(worker.try_index(page(url, body, NOW)));
    }
    worker.flush();
    assert_eq!(hits(&worker, "encrypted"), 3);
    assert_eq!(stats(&worker).pages, 3);
    worker.set_policy(policy(30, &[], &["bank.example"]));
    assert_eq!(hits(&worker, "encrypted"), 2);
    worker.flush();
    assert_eq!(stats(&worker).pages, 2);
    let site = Purge::Site {
        profile: None,
        domain: "news.example".to_owned(),
    };
    assert_eq!(purge(&worker, site), 1);
    assert_eq!(hits(&worker, "encrypted"), 1);
    assert_eq!(purge(&worker, Purge::Everything), 1);
    assert_eq!(hits(&worker, "encrypted"), 0);
    assert!(worker.try_index(page("https://ardia.dev/", "encrypted again", NOW)));
    worker.flush();
    assert_eq!(hits(&worker, "encrypted"), 1);
    worker.wipe_and_stop().unwrap();
    assert!(!path.exists());
    assert!(!worker.try_index(page("https://ardia.dev/", "late", NOW)));
    assert!(ask(&worker, "late").recv().unwrap().is_err());
}

#[test]
fn a_page_purged_while_it_waits_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let (worker, _) = worker(&dir.path().join("race.db"), IndexPolicy::default());
    for round in 0..20 {
        for i in 0..16 {
            let url = format!("https://bank.example/{round}/{i}");
            assert!(worker.try_index(page(&url, "banking", NOW)));
        }
        let early = ask(&worker, "banking");
        purge(&worker, Purge::Profile("default".to_owned()));
        assert_eq!(hits(&worker, "banking"), 0);
        let _ = early.recv().unwrap().unwrap();
    }
    worker.stop();
}

#[test]
fn what_was_stored_and_removed_is_announced() {
    let dir = tempfile::tempdir().unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    let clock: storage::full_text::Clock = Arc::new(|| NOW);
    let worker = FullTextWorker::spawn(
        dir.path().join("told.db"),
        &test_key(4),
        8,
        IndexPolicy::default(),
        clock,
        Arc::new(move |change| {
            let _ = tell.send(change);
        }),
    )
    .unwrap();
    assert!(worker.try_index(page("https://bank.example/", "banking", NOW)));
    worker.flush();
    assert_eq!(told.try_recv(), Ok(Change::Stored));
    worker.set_policy(policy(30, &[], &["bank.example"]));
    worker.flush();
    assert_eq!(told.try_recv(), Ok(Change::Removed));
    worker.set_policy(policy(30, &[], &["news.example"]));
    worker.flush();
    assert!(told.try_recv().is_err(), "nothing changed");
}

#[test]
fn a_capture_from_before_a_deletion_is_never_queued() {
    let dir = tempfile::tempdir().unwrap();
    let (worker, _) = worker(&dir.path().join("late.db"), IndexPolicy::default());
    let deletions = Deletions::default();
    let captured = deletions.since_now();
    deletions.note();
    let url = "https://bank.example/";
    assert!(worker.try_index_all(vec![page(url, "banking", NOW)], &captured));
    worker.flush();
    assert_eq!(hits(&worker, "banking"), 0);
    assert!(worker.try_index_all(vec![page(url, "banking", NOW)], &deletions.since_now()));
    worker.flush();
    assert_eq!(hits(&worker, "banking"), 1);
}

#[test]
fn pages_that_could_not_be_written_are_kept_and_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("full.db");
    let (worker, _) = worker(&path, IndexPolicy::default());
    worker.flush();
    let disk = Connection::open(&path).unwrap();
    let fill = || {
        disk.execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON documents BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .unwrap();
    };
    let free = || disk.execute_batch("DROP TRIGGER full").unwrap();
    fill();
    for name in ["kept", "purged", "blocked", "revisited"] {
        let url = format!("https://{name}.example/");
        assert!(worker.try_index(page(&url, &format!("waiting {name}"), NOW)));
    }
    worker.flush();
    assert_eq!(stats(&worker).pages, 0);
    let site = |domain: &str| Purge::Site {
        profile: None,
        domain: domain.to_owned(),
    };
    purge(&worker, site("purged.example"));
    worker.set_policy(policy(30, &[], &["blocked.example"]));
    assert!(worker.try_index(page("https://revisited.example/", "fresh", NOW + 1)));
    worker.flush();
    assert_eq!(stats(&worker).pages, 0);
    free();
    worker.flush();
    assert_eq!(hits(&worker, "waiting"), 1);
    assert_eq!(hits(&worker, "waiting kept"), 1);
    worker.flush();
    assert_eq!(hits(&worker, "fresh"), 1);
}

#[test]
fn cleanup_follows_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (worker, clock) = worker(&dir.path().join("clock.db"), policy(7, &[], &[]));
    assert!(worker.try_index(page("https://a.example/", "aging", NOW)));
    worker.flush();
    clock.store(NOW + 6 * DAY_MS, Ordering::SeqCst);
    worker.clean_up();
    worker.flush();
    assert_eq!(stats(&worker).pages, 1);
    clock.store(NOW + 8 * DAY_MS, Ordering::SeqCst);
    assert_eq!(hits(&worker, "aging"), 0);
    worker.clean_up();
    worker.flush();
    assert_eq!(stats(&worker).pages, 0);
    worker.stop();
}

#[test]
fn a_steady_stream_of_pages_never_postpones_cleanup() {
    let start = std::time::Instant::now();
    let minutes = |n: u64| std::time::Duration::from_secs(n * 60);
    let week = policy(7, &[], &[]);
    let wait = |oldest| cleanup_wait(oldest, &week, NOW);
    assert_eq!(wait(None), None);
    assert_eq!(wait(Some(NOW - 30 * DAY_MS)), Some(minutes(60)));
    assert_eq!(wait(Some(NOW)), Some(minutes(24 * 60)));
    assert_eq!(
        cleanup_wait(Some(0), &policy(KEEP_FOREVER, &[], &[]), NOW),
        None
    );
    let mut planned = next_cleanup(None, false, wait(Some(NOW - 7 * DAY_MS)), start);
    for step in 1..=20 {
        let now = start + minutes(3 * step);
        planned = next_cleanup(planned, false, wait(Some(NOW - 7 * DAY_MS)), now);
        assert_eq!(planned, Some(start + minutes(60)));
    }
    let after = start + minutes(61);
    assert_eq!(
        next_cleanup(planned, true, wait(Some(NOW)), after),
        Some(after + minutes(24 * 60))
    );
}

#[test]
fn a_damaged_file_or_a_lost_key_rebuilds_an_empty_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("damaged.db");
    std::fs::write(&path, vec![7u8; 64 * 1024]).unwrap();
    let (first, _) = worker(&path, IndexPolicy::default());
    assert!(first.try_index(page("https://a.example/", "recovered", NOW)));
    first.flush();
    assert_eq!(hits(&first, "recovered"), 1);
    first.stop();
    drop(FullTextStore::open(&path, &test_key(4)).unwrap());
    let clock: storage::full_text::Clock = Arc::new(|| NOW);
    let other = FullTextWorker::spawn(
        path,
        &test_key(9),
        8,
        IndexPolicy::default(),
        clock,
        Arc::new(|_| {}),
    )
    .unwrap();
    assert_eq!(hits(&other, "recovered"), 0);
    other.stop();
}

#[test]
fn purging_gives_the_space_back() {
    let mut f = fixture();
    for i in 0..60 {
        let body: String = (0..4_000).map(|n| format!("w{} ", n * 31 + i)).collect();
        f.add(&page(&format!("https://big.example/{i}"), &body, NOW));
    }
    f.store.reclaim().unwrap();
    let before = std::fs::metadata(&f.path).unwrap().len();
    f.store.purge_profile("default").unwrap();
    f.store.reclaim().unwrap();
    let after = std::fs::metadata(&f.path).unwrap().len();
    assert!(after * 10 < before, "{before} then {after}");
}

#[test]
fn no_interleaving_answers_with_a_purged_page() {
    #[derive(Clone, Copy)]
    struct World {
        fence: PurgeFence,
        present: bool,
        queued: u64,
        started: Option<(PurgeFence, Option<bool>)>,
        purges_left: u8,
    }
    fn walk(world: World, depth: u8, answers: &mut usize) {
        if depth == 0 {
            return;
        }
        if world.purges_left > 0 {
            let mut next = world;
            next.queued = next.fence.issue();
            next.purges_left -= 1;
            walk(next, depth - 1, answers);
        }
        if !world.fence.settled() {
            let mut next = world;
            next.present = false;
            next.fence.apply(next.queued);
            walk(next, depth - 1, answers);
        }
        let mut next = world;
        match world.started {
            None if world.fence.settled() => next.started = Some((world.fence, None)),
            None => return,
            Some((fence, None)) => next.started = Some((fence, Some(world.present))),
            Some((fence, Some(saw))) => {
                if world.fence.answers(&fence) {
                    *answers += 1;
                    assert!(
                        !saw || world.purges_left == 2,
                        "answered with a purged page"
                    );
                }
                next.started = None;
            }
        }
        walk(next, depth - 1, answers);
    }
    let mut answers = 0;
    let world = World {
        fence: PurgeFence::default(),
        present: true,
        queued: 0,
        started: None,
        purges_left: 2,
    };
    walk(world, 14, &mut answers);
    assert!(answers > 100);
}

#[test]
fn borrowed_documents_match_their_owner() {
    let doc = item("https://a.example/1", "https://a.example/", "text");
    let IndexDocument { url, source, .. } = doc.borrowed();
    assert_eq!(
        (url, source),
        ("https://a.example/1", Some("https://a.example/"))
    );
}
