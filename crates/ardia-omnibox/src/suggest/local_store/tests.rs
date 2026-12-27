use super::*;

#[test]
fn a_delete_the_disk_refuses_removes_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let page = LocalPage {
        url: "https://a.example/".to_owned(),
        visit_count: 1,
        ..LocalPage::default()
    };
    let pages = [StorablePage::new(Browsing::Regular, &page).unwrap()];
    let store = LocalStore::open(folder.path()).unwrap();
    store.record_history(store.sync_ticket(), &pages).unwrap();
    let refuse_writes = "PRAGMA query_only = ON";
    store.disk.lock().execute_batch(refuse_writes).unwrap();

    assert!(store.delete_url(&page.url).is_err());
    assert!(store.query_instant("", 0, 9).is_empty());
    assert!(!folder.path().join(DATABASE_FILE).exists());

    store.record_history(store.sync_ticket(), &pages).unwrap();
    assert_eq!(store.query_instant("a.ex", 0, 9), [page]);
    drop(store);
    let next = LocalStore::open(folder.path()).unwrap();
    assert!(next.query_instant("", 0, 9).is_empty());
}
