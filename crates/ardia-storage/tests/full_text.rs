use std::sync::mpsc;

use ardia_browsing_core::history::DAY_MS;
use ardia_browsing_core::history_index::parse_full_text_query;
use ardia_storage::full_text::{
    BoundedQueue, FullTextStore, FullTextWorker, IndexDocument, OwnedIndexDocument, UpsertOutcome,
};
use rusqlite::Connection;

fn test_key(seed: u8) -> [u8; 32] {
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = seed.wrapping_add(i as u8).wrapping_mul(37);
    }
    key
}

#[test]
fn encrypted_at_rest_round_trip_and_zero_plaintext_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history-ft.db");
    let key = test_key(1);
    let now = 200 * DAY_MS;

    {
        let mut store = FullTextStore::open(&path, &key).unwrap();
        let outcome = store
            .upsert(
                &IndexDocument {
                    profile: "default",
                    url: "https://secret.example.com/vault/notes#section",
                    title: "Secret Quantum Blueprint",
                    body: "SuperSecretNeedleToken inside encrypted browsing archive.",
                    visited_ms: now,
                },
                30,
                now,
            )
            .unwrap();
        assert_eq!(outcome, UpsertOutcome::Indexed);

        let dedup = store
            .upsert(
                &IndexDocument {
                    profile: "default",
                    url: "https://secret.example.com/vault/notes",
                    title: "Secret Quantum Blueprint",
                    body: "SuperSecretNeedleToken inside encrypted browsing archive.",
                    visited_ms: now + 5_000,
                },
                30,
                now + 5_000,
            )
            .unwrap();
        assert_eq!(dedup, UpsertOutcome::Deduplicated);
    }

    let raw = std::fs::read(&path).unwrap();
    for forbidden in [
        b"SuperSecretNeedleToken".as_slice(),
        b"secret.example.com".as_slice(),
        b"Quantum Blueprint".as_slice(),
        b"browsing archive".as_slice(),
    ] {
        assert!(
            !raw.windows(forbidden.len()).any(|w| w == forbidden),
            "plaintext leaked to disk"
        );
    }

    let wrong = FullTextStore::open(&path, &test_key(99));
    assert!(wrong.is_err());

    let store = FullTextStore::open(&path, &key).unwrap();
    let hits = store
        .search("default", &parse_full_text_query("supersecret"), 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].url, "https://secret.example.com/vault/notes");
    assert!(hits[0].snippet.iter().any(|part| part.matched));
}

#[test]
fn tampered_ciphertext_and_nonce_fail_authentication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tamper.db");
    let key = test_key(2);
    let now = 100 * DAY_MS;

    {
        let mut store = FullTextStore::open(&path, &key).unwrap();
        store
            .upsert(
                &IndexDocument {
                    profile: "default",
                    url: "https://example.com/page",
                    title: "Title",
                    body: "authentic encrypted payload",
                    visited_ms: now,
                },
                30,
                now,
            )
            .unwrap();
    }

    {
        let conn = Connection::open(&path).unwrap();
        let mut blob: Vec<u8> = conn
            .query_row("SELECT ciphertext FROM documents LIMIT 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        blob[0] ^= 0x01;
        conn.execute("UPDATE documents SET ciphertext = ?1", [blob])
            .unwrap();
    }

    let store = FullTextStore::open(&path, &key).unwrap();
    let res = store.search("default", &parse_full_text_query("authentic"), 10);
    assert!(res.is_err());
}

#[test]
fn retention_site_exclusion_purge_and_scoped_search() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scoped.db");
    let key = test_key(3);
    let now = 500 * DAY_MS;

    let mut store = FullTextStore::open(&path, &key).unwrap();
    store
        .upsert(
            &IndexDocument {
                profile: "default",
                url: "https://docs.example.com/guide/a",
                title: "Guide A",
                body: "Rust lifetime ownership rules in detail",
                visited_ms: now - 2 * DAY_MS,
            },
            30,
            now,
        )
        .unwrap();
    store
        .upsert(
            &IndexDocument {
                profile: "default",
                url: "https://docs.example.com/guide/b",
                title: "Guide B",
                body: "Rust lifetime borrowing examples",
                visited_ms: now - DAY_MS,
            },
            30,
            now,
        )
        .unwrap();
    store
        .upsert(
            &IndexDocument {
                profile: "default",
                url: "https://notexample.com/blog",
                title: "Other Blog",
                body: "Rust lifetime comparisons",
                visited_ms: now - 10 * DAY_MS,
            },
            30,
            now,
        )
        .unwrap();

    let url_hits = store
        .search(
            "default",
            &parse_full_text_query("url:https://docs.example.com/guide/a lifetime"),
            10,
        )
        .unwrap();
    assert_eq!(url_hits.len(), 1);
    assert_eq!(url_hits[0].url, "https://docs.example.com/guide/a");

    let site_hits = store
        .search(
            "default",
            &parse_full_text_query("site:example.com lifetime"),
            10,
        )
        .unwrap();
    assert_eq!(site_hits.len(), 2);

    let purged_site = store.purge_site("default", "example.com").unwrap();
    assert_eq!(purged_site, 2);
    assert_eq!(store.document_count().unwrap(), 1);

    let remaining = store
        .search("default", &parse_full_text_query("lifetime"), 10)
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].url, "https://notexample.com/blog");

    let pruned = store.prune_expired(7, now).unwrap();
    assert_eq!(pruned, 1);
    assert_eq!(store.document_count().unwrap(), 0);
}

#[test]
fn worker_handles_backpressure_search_and_full_wipe() {
    let mut queue = BoundedQueue::new(4);
    for i in 0..10 {
        let ok = queue.try_push(i);
        assert_eq!(ok, i < 4);
    }
    assert_eq!(queue.len(), 4);
    assert_eq!(queue.dropped(), 6);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.db");
    let key = test_key(4);
    let now = 300 * DAY_MS;
    let worker = FullTextWorker::spawn(path.clone(), key, 8).unwrap();

    assert!(worker.try_index(OwnedIndexDocument {
        profile: "p1".to_owned(),
        url: "https://ardia.dev/docs".to_owned(),
        title: "Ardia Docs".to_owned(),
        body: "Zero blocking encrypted local search engine".to_owned(),
        visited_ms: now,
        retention_days: 7,
        now_ms: now,
    }));
    assert_eq!(worker.dropped_count(), 0);
    worker.flush();

    let (tx, rx) = mpsc::sync_channel(1);
    worker.search(
        "p1".to_owned(),
        parse_full_text_query("site:ardia.dev encrypted"),
        5,
        tx,
    );
    let hits = rx.recv().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].url, "https://ardia.dev/docs");

    worker.wipe_and_stop();
    assert!(!path.exists());
}
