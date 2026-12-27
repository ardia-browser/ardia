use ardia_omnibox::local_store::{
    Browsing, DATABASE_FILE, LocalPage, LocalStore, LocalStoreError, MOST_BOOKMARKS, MOST_PAGES,
    StorablePage,
};
use proptest::prelude::*;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const DAY: i64 = 86_400_000;
const NOW: i64 = 1_798_000_000_000;

fn page(url: &str, title: &str, visits: u32, typed: u32, days_ago: i64) -> LocalPage {
    LocalPage {
        url: url.to_owned(),
        title: title.to_owned(),
        visit_count: visits,
        typed_count: typed,
        last_visit_ms: NOW - days_ago * DAY,
        ..LocalPage::default()
    }
}

fn storable(pages: &[LocalPage]) -> Vec<StorablePage> {
    pages
        .iter()
        .map(|page| StorablePage::new(Browsing::Regular, page).expect("a storable page"))
        .collect()
}

fn record(store: &LocalStore, pages: &[LocalPage]) {
    store
        .record_history(store.sync_ticket(), &storable(pages))
        .expect("history is recorded");
}

fn opened(folder: &Path) -> LocalStore {
    LocalStore::open(folder).expect("the cache opens")
}

fn with(pages: &[LocalPage]) -> (TempDir, LocalStore) {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let store = opened(folder.path());
    record(&store, pages);
    (folder, store)
}

fn found(store: &LocalStore, typed: &str) -> Vec<String> {
    let pages = store.query_instant(typed, NOW, usize::MAX);
    pages.into_iter().map(|page| page.url).collect()
}

fn everything(store: &LocalStore) -> BTreeMap<String, LocalPage> {
    let pages = store.query_instant("", NOW, usize::MAX);
    pages.into_iter().map(|p| (p.url.clone(), p)).collect()
}

fn on_disk(folder: &Path, text: &str) -> bool {
    fs::read_dir(folder)
        .expect("the folder lists")
        .map(|entry| fs::read(entry.expect("an entry").path()).expect("a readable file"))
        .any(|bytes| {
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        })
}

#[test]
fn a_new_launch_answers_from_the_last_one_with_no_engine() {
    let mut mail = page("https://Mail.Example.com", "Inbox", 9, 4, 0);
    mail.favicon_url = Some("https://mail.example.com/icon.png".to_owned());
    let (folder, store) = with(&[mail.clone(), page("https://b.example/", "Other", 1, 0, 3)]);
    drop(store);
    let store = opened(folder.path());
    mail.url = "https://mail.example.com/".to_owned();
    assert_eq!(store.query_instant("mai", NOW, 5), [mail]);
}

#[test]
fn addresses_and_titles_match_by_prefix_word_and_substring() {
    let (_folder, store) = with(&[
        page("https://github.com/", "Code", 2, 0, 0),
        page("https://github.com/atlas/docs", "Atlas handbook", 2, 0, 0),
        page("https://news.example/story", "Tigers win", 2, 0, 0),
    ]);
    let (root, docs) = ("https://github.com/", "https://github.com/atlas/docs");
    for typed in [
        "git",
        "github.com",
        "github.com/",
        "https://www.github.com/",
        "GITHUB",
    ] {
        assert!(found(&store, typed).contains(&root.to_owned()), "{typed}");
    }
    for typed in [
        "atlas",
        "handbook",
        "docs",
        "github atlas",
        "github.com/atl",
    ] {
        assert_eq!(found(&store, typed), [docs], "{typed}");
    }
    assert_eq!(found(&store, "iger"), ["https://news.example/story"]);
    assert!(found(&store, "zebra").is_empty());
}

#[test]
fn typed_addresses_lead_and_more_typing_never_ranks_lower() {
    let (_folder, store) = with(&[
        page("https://docs-a.example/", "", 10, 0, 1),
        page("https://docs-b.example/", "", 5, 3, 1),
    ]);
    assert_eq!(found(&store, "docs")[0], "https://docs-b.example/");
    for typed in 0..12 {
        let (_folder, store) = with(&[
            page("https://docs-a.example/", "", 12, typed, 1),
            page("https://docs-b.example/", "", 12, typed + 1, 1),
        ]);
        assert_eq!(
            found(&store, "docs")[0],
            "https://docs-b.example/",
            "{typed}"
        );
    }
}

#[test]
fn recent_and_bookmarked_pages_lead_equal_ones() {
    let first = page("https://docs-a.example/", "", 4, 1, 200);
    let second = page("https://docs-b.example/", "", 4, 1, 1);
    let (_folder, store) = with(&[first.clone(), second.clone()]);
    assert_eq!(found(&store, "docs")[0], second.url);

    let first = page(&first.url, "", 4, 1, 1);
    let (_folder, store) = with(&[first.clone(), second.clone()]);
    assert_eq!(found(&store, "docs")[0], first.url);
    store
        .replace_bookmarks(&storable(std::slice::from_ref(&second)))
        .expect("bookmarks");
    assert_eq!(found(&store, "docs")[0], second.url);
}

#[test]
fn a_full_cache_answers_the_same_whatever_order_it_was_filled_in() {
    let mut pages: Vec<_> = (0..MOST_PAGES)
        .map(|n| {
            let url = format!("https://site{}.example/docs/{n}", n % 700);
            let used = u32::try_from(n % 13).expect("small") + 1;
            page(&url, &format!("Note {n}"), used, used % 3, (n % 90) as i64)
        })
        .collect();
    let (_folder, forward) = with(&pages);
    pages.reverse();
    let (_folder, backward) = with(&pages);
    for typed in ["s", "site6", "note 99", "docs/4", "example"] {
        let first = forward.query_instant(typed, NOW, 8);
        assert_eq!(first.len(), 8, "{typed}");
        assert_eq!(first, backward.query_instant(typed, NOW, 8), "{typed}");
        let all = forward.query_instant(typed, NOW, usize::MAX);
        assert_eq!(first, all[..8], "{typed}");
    }
}

#[test]
#[ignore = "@mantrakp04 until 2027-03-31: opt-in timing benchmark #17741, cargo test --release -p ardia-omnibox --test local_store -- --ignored --nocapture"]
fn a_full_cache_answers_in_under_a_millisecond() {
    let pages: Vec<_> = (0..MOST_PAGES)
        .map(|n| {
            let url = format!("https://site{}.example/docs/section/{n}?view=list", n % 700);
            page(
                &url,
                &format!("Meeting notes for project {n}"),
                3,
                1,
                (n % 90) as i64,
            )
        })
        .collect();
    let (folder, store) = with(&pages);
    drop(store);
    let start = std::time::Instant::now();
    let store = opened(folder.path());
    println!("open with {MOST_PAGES} pages: {:?}", start.elapsed());
    for typed in ["s", "e", "site42", "meeting", "project 77", "zebra", ""] {
        let mut times: Vec<_> = (0..500)
            .map(|_| {
                let start = std::time::Instant::now();
                std::hint::black_box(store.query_instant(typed, NOW, 8));
                start.elapsed()
            })
            .collect();
        times.sort_unstable();
        println!("{typed:?}: p50 {:?}, p99 {:?}", times[250], times[495]);
        assert!(times[250].as_micros() < 1000, "{typed:?}: {:?}", times[250]);
    }
}

#[test]
fn a_deleted_page_is_gone_from_memory_disk_and_the_next_launch() {
    type Delete = fn(&LocalStore) -> Result<(), LocalStoreError>;
    let deletes: [(&str, Delete); 4] = [
        ("url", |s| s.delete_url("https://WWW.secret.example/plan")),
        ("host", |s| s.delete_host("secret.example")),
        ("since", |s| s.delete_since(NOW - DAY)),
        ("all", |s| s.clear_all()),
    ];
    for (name, delete) in deletes {
        let (folder, store) = with(&[
            page("https://www.secret.example/plan", "Hushed", 3, 1, 0),
            page("https://kept.example/", "Kept", 3, 1, 9),
        ]);
        assert!(on_disk(folder.path(), "secret.example/plan"), "{name}");
        delete(&store).expect(name);
        assert!(found(&store, "secret").is_empty(), "{name}");
        for left in ["secret.example", "Hushed"] {
            assert!(!on_disk(folder.path(), left), "{name} left {left}");
        }
        assert_eq!(found(&store, "kept").is_empty(), name == "all", "{name}");
        drop(store);
        assert!(found(&opened(folder.path()), "secret").is_empty(), "{name}");
    }
}

#[test]
fn a_bookmark_outlives_its_history_and_keeps_nothing_from_it() {
    let mut visited = page("https://a.example/", "Private page title", 7, 2, 0);
    visited.favicon_url = Some("https://a.example/visited.png".to_owned());
    let (folder, store) = with(&[visited.clone()]);
    let mark = page("https://a.example/", "My mark", 0, 0, 0);
    store
        .replace_bookmarks(&storable(&[mark]))
        .expect("bookmarks");
    record(&store, &[visited]);
    store.delete_host("a.example").expect("deleted");
    let left = LocalPage {
        url: "https://a.example/".to_owned(),
        title: "My mark".to_owned(),
        is_bookmark: true,
        ..LocalPage::default()
    };
    assert_eq!(store.query_instant("", NOW, 9), [left]);
    assert!(!on_disk(folder.path(), "Private page title"));
    assert!(!on_disk(folder.path(), "visited.png"));
    store.replace_bookmarks(&[]).expect("no bookmarks");
    assert!(everything(&store).is_empty());
}

#[test]
fn history_read_before_a_deletion_cannot_bring_pages_back() {
    let pages = [page("https://a.example/", "A", 1, 0, 0)];
    let (_folder, store) = with(&pages);
    let asked = store.sync_ticket();
    store.clear_all().expect("cleared");
    let late = store.record_history(asked, &storable(&pages));
    assert!(matches!(late, Err(LocalStoreError::Refused(_))), "{late:?}");
    assert!(everything(&store).is_empty());
    record(&store, &pages);
    assert_eq!(everything(&store).len(), 1);
}

#[test]
fn incognito_and_unsafe_pages_cannot_be_made_storable() {
    let visit = page("https://a.example/", "A", 1, 0, 0);
    assert!(StorablePage::new(Browsing::Incognito, &visit).is_none());
    for url in [
        "",
        "a.example",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ardia://settings",
        "https://me:secret@a.example/",
        "https://a.example/\u{202e}gpj",
        "https://a.example/\nx",
        &format!("https://a.example/{}", "x".repeat(4096)),
    ] {
        let page = page(url, "A", 1, 0, 0);
        assert!(
            StorablePage::new(Browsing::Regular, &page).is_none(),
            "{url}"
        );
    }
}

#[test]
fn the_cache_stays_bounded_and_drops_little_used_old_pages_first() {
    let mut pages: Vec<_> = (0..MOST_PAGES)
        .map(|n| page(&format!("https://n{n}.example/"), "", 1, 0, 30))
        .collect();
    pages[0] = page("https://typed.example/", "", 1, 1, 300);
    pages[1] = page("https://oldest.example/", "", 1, 0, 200);
    let (_folder, store) = with(&pages);
    record(&store, &[page("https://new.example/", "", 1, 0, 0)]);
    assert_eq!(everything(&store).len(), MOST_PAGES);
    assert!(found(&store, "oldest").is_empty());
    assert_eq!(found(&store, "typed").len(), 1);
    assert_eq!(found(&store, "new.").len(), 1);

    let marks: Vec<_> = (0..=MOST_BOOKMARKS)
        .map(|n| page(&format!("https://mark{n}.example/"), "", 0, 0, 0))
        .collect();
    store
        .replace_bookmarks(&storable(&marks))
        .expect("bookmarks");
    let kept = everything(&store);
    assert_eq!(kept.len(), MOST_PAGES);
    let marked = kept.values().filter(|page| page.is_bookmark).count();
    assert_eq!(marked, MOST_BOOKMARKS);
}

#[test]
fn a_file_this_version_did_not_write_is_replaced_by_an_empty_cache() {
    type Damage = fn(&Path);
    let edits: [(&str, Damage); 6] = [
        ("garbage", |path| {
            fs::write(path, "not a database".repeat(900)).expect("written");
        }),
        ("cut short", |path| {
            let bytes = fs::read(path).expect("read");
            fs::write(path, &bytes[..bytes.len() / 2]).expect("written");
        }),
        ("a newer version", |path| {
            edit(path, "PRAGMA user_version = 2")
        }),
        ("an extra trigger", |path| {
            edit(
                path,
                "CREATE TRIGGER t AFTER DELETE ON pages BEGIN SELECT 1; END",
            );
        }),
        ("a script address", |path| {
            edit(path, "UPDATE pages SET url = 'javascript:alert(1)'");
        }),
        ("a wrong host", |path| {
            edit(path, "UPDATE pages SET host = 'b'")
        }),
    ];
    for (name, damage) in edits {
        let (folder, store) = with(&[page("https://a.example/", "A", 1, 0, 0)]);
        drop(store);
        damage(&folder.path().join(DATABASE_FILE));
        let store = opened(folder.path());
        assert!(everything(&store).is_empty(), "{name}");
        record(&store, &[page("https://b.example/", "B", 1, 0, 0)]);
        drop(store);
        assert_eq!(everything(&opened(folder.path())).len(), 1, "{name}");
    }
}

fn edit(path: &Path, sql: &str) {
    let conn = Connection::open(path).expect("opened");
    conn.execute_batch(sql).expect("edited");
}

#[test]
fn a_cache_in_use_is_refused_and_left_alone() {
    let (folder, store) = with(&[page("https://a.example/", "A", 1, 0, 0)]);
    let second = LocalStore::open(folder.path()).err();
    assert!(
        matches!(second, Some(LocalStoreError::Sqlite(_))),
        "{second:?}"
    );
    record(&store, &[page("https://b.example/", "B", 1, 0, 0)]);
    drop(store);
    assert_eq!(everything(&opened(folder.path())).len(), 2);
}

#[derive(Clone, Debug)]
enum Step {
    Record(Vec<(usize, u32, u32, i64)>),
    Bookmark(Vec<usize>),
    DeleteUrl(usize),
    DeleteHost(usize),
    DeleteSince(i64),
    Clear,
    Reopen,
}

const URLS: [&str; 5] = [
    "https://a.example/",
    "https://a.example/one",
    "https://www.a.example/two",
    "https://sub.a.example/",
    "https://b.example:8080/",
];
const HOSTS: [&str; 3] = ["a.example", "sub.a.example", "b.example"];
const HOST_OF: [usize; 5] = [0, 0, 0, 1, 2];

fn step() -> impl Strategy<Value = Step> {
    let visit = (0..URLS.len(), 1..5_u32, 0..3_u32, 0..6_i64);
    prop_oneof![
        3 => prop::collection::vec(visit, 1..4).prop_map(Step::Record),
        2 => prop::collection::hash_set(0..URLS.len(), 0..4)
            .prop_map(|marks| Step::Bookmark(marks.into_iter().collect())),
        1 => (0..URLS.len()).prop_map(Step::DeleteUrl),
        1 => (0..HOSTS.len()).prop_map(Step::DeleteHost),
        1 => (0..6_i64).prop_map(Step::DeleteSince),
        1 => Just(Step::Clear),
        1 => Just(Step::Reopen),
    ]
}

fn forget(model: &mut BTreeMap<String, LocalPage>, gone: impl Fn(&LocalPage) -> bool) {
    model.retain(|_, page| page.is_bookmark || !gone(page));
    for page in model.values_mut().filter(|page| gone(page)) {
        (page.visit_count, page.typed_count, page.last_visit_ms) = (0, 0, 0);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_sequence_of_writes_and_deletes_matches_a_plain_map(
        steps in prop::collection::vec(step(), 1..14),
    ) {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let mut store = opened(folder.path());
        let mut model = BTreeMap::<String, LocalPage>::new();
        for step in steps {
            match step {
                Step::Record(visits) => {
                    let pages: Vec<_> = visits.iter()
                        .map(|&(at, visits, typed, days)| page(URLS[at], "", visits, typed, days))
                        .collect();
                    record(&store, &pages);
                    for page in pages {
                        let is_bookmark = model.get(&page.url).is_some_and(|p| p.is_bookmark);
                        model.insert(page.url.clone(), LocalPage { is_bookmark, ..page });
                    }
                }
                Step::Bookmark(marks) => {
                    let pages: Vec<_> = marks.iter().map(|&at| page(URLS[at], "", 0, 0, 0)).collect();
                    store.replace_bookmarks(&storable(&pages)).expect("bookmarks");
                    for page in model.values_mut() {
                        page.is_bookmark = false;
                    }
                    for at in marks {
                        let url = URLS[at].to_owned();
                        let known = model.entry(url.clone()).or_default();
                        (known.url, known.is_bookmark) = (url, true);
                    }
                    model.retain(|_, page| page.is_bookmark || page.visit_count > 0);
                }
                Step::DeleteUrl(at) => {
                    store.delete_url(URLS[at]).expect("deleted");
                    forget(&mut model, |page| page.url == URLS[at]);
                }
                Step::DeleteHost(host) => {
                    store.delete_host(HOSTS[host]).expect("deleted");
                    let of = |url: &str| URLS.iter().position(|known| *known == url).map(|at| HOST_OF[at]);
                    forget(&mut model, |page| of(&page.url) == Some(host));
                }
                Step::DeleteSince(days) => {
                    let from = NOW - days * DAY;
                    store.delete_since(from).expect("deleted");
                    forget(&mut model, |page| page.last_visit_ms >= from);
                }
                Step::Clear => {
                    store.clear_all().expect("cleared");
                    model.clear();
                }
                Step::Reopen => {
                    drop(store);
                    store = opened(folder.path());
                }
            }
            prop_assert_eq!(&everything(&store), &model);
        }
        drop(store);
        prop_assert_eq!(&everything(&opened(folder.path())), &model);
    }

    #[test]
    fn whatever_is_stored_reads_back_unchanged(url in "https?://[a-z]{1,8}\\.[a-z]{2,4}(/[ -~]{0,24})?", title in ".{0,40}") {
        let page = page(&url, &title, 1, 0, 0);
        if let Some(kept) = StorablePage::new(Browsing::Regular, &page) {
            let folder = tempfile::tempdir().expect("a scratch folder");
            let store = opened(folder.path());
            store.record_history(store.sync_ticket(), &[kept]).expect("recorded");
            let before = everything(&store);
            drop(store);
            prop_assert_eq!(before.len(), 1);
            prop_assert_eq!(before, everything(&opened(folder.path())));
        }
    }
}
