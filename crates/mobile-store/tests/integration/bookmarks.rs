use mobile_store::bookmarks::{Bookmark, BookmarkKind};
use mobile_store::{DATABASE_FILE, Store, StoreEvent};
use parking_lot::Mutex;
use std::sync::Arc;

fn item(id: &str, parent: Option<&str>) -> Bookmark {
    let link = id == "link";
    Bookmark {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        space_id: None,
        kind: if link {
            BookmarkKind::Bookmark
        } else {
            BookmarkKind::Folder
        },
        title: id.into(),
        url: link.then(|| "https://before.example/".into()),
        position: 1.0,
        updated_ms: 1,
    }
}

fn check_tree(store: &Store, space: Option<&str>, expected: &[Bookmark]) {
    let mut pending = vec![None];
    let mut seen = std::collections::HashSet::new();
    while let Some(parent) = pending.pop() {
        let children = store.bookmark_children(space, parent.as_deref()).unwrap();
        let mut wanted: Vec<_> = expected
            .iter()
            .filter(|b| b.parent_id == parent)
            .cloned()
            .collect();
        wanted.sort_by(|a, b| a.position.total_cmp(&b.position).then(a.id.cmp(&b.id)));
        for child in &mut wanted {
            child.space_id = space.map(str::to_owned);
        }
        assert_eq!(children, wanted);
        for child in children {
            assert!(seen.insert(child.id.clone()));
            if child.kind == BookmarkKind::Folder {
                pending.push(Some(child.id));
            }
        }
    }
    assert_eq!(seen.len(), expected.len());
}

#[test]
fn bookmark_replacements_keep_each_space_intact_on_id_collisions() {
    for (source, target) in [
        (None, Some("work")),
        (Some("work"), None),
        (Some("home"), Some("work")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let store = Store::open(dir.path(), false, Arc::new(move |e| sink.lock().push(e))).unwrap();
        let tree = [item("a", None), item("link", Some("a"))];
        let old = [item("old", None)];
        store
            .replace_bookmarks(source.map(str::to_owned), tree.to_vec())
            .unwrap();
        store
            .replace_bookmarks(target.map(str::to_owned), old.to_vec())
            .unwrap();
        for id in ["a", "link", "b"] {
            events.lock().clear();
            let batch = vec![item("b", None), item(id, None)];
            let result = store.replace_bookmarks(target.map(str::to_owned), batch);
            check_tree(&store, source, &tree);
            check_tree(&store, target, &old);
            assert!(result.is_err());
            assert!(
                !events
                    .lock()
                    .iter()
                    .any(|e| matches!(e, StoreEvent::BookmarksChanged))
            );
        }
        store.close().unwrap();
        let reopened = Store::open(dir.path(), true, Arc::new(|_| {})).unwrap();
        check_tree(&reopened, source, &tree);
        check_tree(&reopened, target, &old);
    }
}

#[test]
fn bookmark_parent_graphs_keep_all_edits_reachable_in_either_input_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| {})).unwrap();
    let mut previous = Vec::new();
    let parents = [Some("gone"), Some("link"), Some("a"), Some("b"), None];
    for a in parents {
        for b in parents {
            for link in parents {
                let mut batch = vec![item("a", a), item("b", b), item("link", link)];
                for edited in [false, true] {
                    if edited {
                        batch[0].title = "Renamed".into();
                        batch[1].position = 0.0;
                        batch[2].url = Some("https://after.example/".into());
                        batch.reverse();
                    }
                    let result = store.replace_bookmarks(None, batch.clone());
                    if a == Some("a")
                        || b == Some("b")
                        || link == Some("link")
                        || (a == Some("b") && b == Some("a"))
                    {
                        assert!(result.is_err());
                    } else {
                        assert_eq!(result.unwrap(), 3);
                        previous.clone_from(&batch);
                        for node in &mut previous {
                            if matches!(node.parent_id.as_deref(), Some("link" | "gone")) {
                                node.parent_id = None;
                            }
                        }
                    }
                    check_tree(&store, None, &previous);
                }
            }
        }
    }
    store.close().unwrap();
    let reopened = Store::open(dir.path(), true, Arc::new(|_| {})).unwrap();
    check_tree(&reopened, None, &previous);
}

#[test]
fn clearing_a_space_does_not_cascade_through_an_old_cross_space_bookmark_edge() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), false, Arc::new(|_| {})).unwrap();
    store
        .replace_bookmarks(None, vec![item("a", None), item("link", Some("a"))])
        .unwrap();
    store.close().unwrap();
    let conn = rusqlite::Connection::open(dir.path().join(DATABASE_FILE)).unwrap();
    conn.execute("UPDATE bookmarks SET space_id = 'work' WHERE id = 'a'", [])
        .unwrap();
    drop(conn);
    let reopened = Store::open(dir.path(), true, Arc::new(|_| {})).unwrap();
    reopened
        .replace_bookmarks(Some("work".into()), Vec::new())
        .unwrap();
    check_tree(&reopened, None, &[item("link", None)]);
    check_tree(&reopened, Some("work"), &[]);
}
