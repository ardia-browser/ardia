use std::sync::Arc;

use ardia_mobile_store::Store;
use ardia_mobile_store::history::{HISTORY_RETENTION_MS, Transition, VisitInput};

const PAGE: &str = "https://a.example/";

fn visited(store: &Store, url: &str, space: Option<&str>, visited_ms: i64) -> i64 {
    let visit = VisitInput {
        url: url.to_owned(),
        title: String::new(),
        transition: Transition::Link,
        space_id: space.map(str::to_owned),
        visited_ms,
        is_private: false,
    };
    store.record_visit(&visit).unwrap().unwrap().id
}

fn covers(store: &Store) -> bool {
    store.take_gone_pages().covers(PAGE, None)
}

#[test]
fn every_deletion_says_which_pages_are_gone_and_says_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| ())).unwrap();
    let urls = || vec![PAGE.to_owned()];
    let deletions: [(&str, &dyn Fn(i64)); 6] = [
        ("one visit", &|id| {
            store.delete_visits(vec![id]).unwrap();
        }),
        ("an address", &|_| {
            store.delete_history_urls(urls(), None).unwrap();
        }),
        ("another computer", &|_| {
            let space = Some(Some("work".to_owned()));
            store.delete_history_urls(urls(), space).unwrap();
            store.delete_history_urls(urls(), Some(None)).unwrap();
        }),
        ("another computer, from the old app", &|_| {
            let receipt = "a".repeat(64);
            let space = Some("work".to_owned());
            store
                .apply_legacy_removal(urls(), space, true, &receipt)
                .unwrap();
        }),
        ("a time range", &|_| {
            store.delete_history_range(0, 100).unwrap();
        }),
        ("everything", &|_| {
            store.clear_history().unwrap();
        }),
    ];
    for (what, delete) in deletions {
        let id = visited(&store, PAGE, None, 5);
        assert!(!covers(&store), "before {what}");
        delete(id);
        assert!(covers(&store), "after {what}");
        assert!(store.take_gone_pages().is_empty(), "{what}, asked again");
    }
}

#[test]
fn the_daily_clean_up_and_a_repeated_removal_take_no_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| ())).unwrap();
    visited(&store, PAGE, None, 1);
    assert_eq!(store.prune_history(HISTORY_RETENTION_MS + 2).unwrap(), 1);
    assert!(store.take_gone_pages().is_empty());

    let receipt = "b".repeat(64);
    let remove = || store.apply_legacy_removal(vec![PAGE.to_owned()], None, false, &receipt);
    remove().unwrap();
    assert!(covers(&store));
    visited(&store, PAGE, None, 2);
    assert_eq!(remove().unwrap(), 0);
    assert!(store.take_gone_pages().is_empty());
}

#[test]
fn a_page_deleted_in_one_space_stays_in_the_space_that_still_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| ())).unwrap();
    let here = visited(&store, PAGE, Some("home"), 1);
    visited(&store, PAGE, Some("work"), 2);
    store.delete_visits(vec![here]).unwrap();
    let gone = store.take_gone_pages();
    assert!(gone.covers(PAGE, Some("home")));
    assert!(!gone.covers(PAGE, Some("work")));
}

#[test]
fn a_page_visited_again_before_the_app_asks_is_not_gone() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| ())).unwrap();
    for (at, everything) in [(1, false), (3, true)] {
        let id = visited(&store, PAGE, None, at);
        let other = visited(&store, "https://b.example/", None, at);
        if everything {
            store.clear_history().unwrap();
        } else {
            store.delete_visits(vec![id, other]).unwrap();
        }
        let moved = visited(&store, "https://c.example/", None, at + 1);
        store
            .amend_visit(moved, Some(PAGE.to_owned()), None)
            .unwrap();
        let gone = store.take_gone_pages();
        assert!(!gone.covers(PAGE, None), "everything: {everything}");
        assert!(gone.covers("https://b.example/", None));
    }
}
