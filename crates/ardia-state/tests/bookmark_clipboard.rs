mod common;

use ardia_state::BrowserStore;
use ardia_state::actions::Action;
use ardia_state::bookmarks::{BookmarkClipboardCommand, BookmarkNode, BookmarkTree};
use ardia_state::groups::{FolderLook, GroupColor};
use ardia_state::ids::{BookmarkId, IdGen, ProfileId};
use common::{T0, World, check_invariants};
use serde_json::json;
use std::sync::Arc;

const FOLDER: &str = "00000000-0000-4000-8000-0000000000f1";
const INNER: &str = "00000000-0000-4000-8000-0000000000f2";
const LINK: &str = "00000000-0000-4000-8000-0000000000a1";
const DEEP: &str = "00000000-0000-4000-8000-0000000000a2";

fn work_profile(w: &mut World) -> ProfileId {
    w.act(Action::CreateProfile {
        name: "Work".into(),
        color: None,
        icon: None,
    })
    .profile
    .expect("a profile")
}

fn seed(w: &mut World) {
    let roots = BookmarkTree::new("", T0);
    let (bar, other) = (roots.bar(), roots.other());
    let nodes: Vec<BookmarkNode> = serde_json::from_value(json!([
        {"kind": "folder", "id": bar.as_str(), "parentId": null, "title": "Bookmarks Bar", "children": [FOLDER], "addedAt": 1},
        {"kind": "folder", "id": other.as_str(), "parentId": null, "title": "Other Bookmarks", "children": [], "addedAt": 1},
        {"kind": "folder", "id": FOLDER, "parentId": bar.as_str(), "title": "Nested", "children": [LINK, INNER], "addedAt": 2},
        {"kind": "url", "id": LINK, "parentId": FOLDER, "title": "Example", "url": "https://example.test/", "favicon": "data:image/png;base64,AA==", "addedAt": 3},
        {"kind": "folder", "id": INNER, "parentId": FOLDER, "title": "Inner", "children": [DEEP], "addedAt": 4},
        {"kind": "url", "id": DEEP, "parentId": INNER, "title": "Deep", "url": "https://deep.test/", "favicon": null, "addedAt": 5}
    ]))
    .unwrap();
    let tree = BookmarkTree::from_nodes("", nodes, T0);
    Arc::make_mut(&mut w.state.bookmarks).insert(String::new(), Arc::new(tree));
}

fn add(w: &mut World, profile: &ProfileId, title: &str) -> BookmarkId {
    w.act(Action::AddBookmarkAt {
        profile: profile.clone(),
        parent: None,
        index: None,
        title: title.into(),
        url: format!("https://{title}.test/"),
    })
    .bookmark
    .expect("a bookmark")
}

fn children(w: &World, profile: &ProfileId, folder: &str) -> Vec<String> {
    w.state
        .bookmarks_of(profile)
        .unwrap()
        .children(folder)
        .iter()
        .map(|id| id.as_str().to_owned())
        .collect()
}

#[test]
fn copying_a_nested_folder_makes_new_ids_and_keeps_every_field() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = work_profile(&mut w);
    seed(&mut w);
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Copy {
        profile: home.clone(),
        ids: vec![BookmarkId::new(FOLDER)],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));

    let tree = w.state.bookmarks_of(&work).unwrap();
    let copies = tree.children(tree.bar().as_str()).to_vec();
    assert_eq!(copies.len(), 1);
    let BookmarkNode::Folder {
        title: folder_title,
        children: copy_children,
        ..
    } = tree.get(copies[0].as_str()).unwrap()
    else {
        panic!("the copy of a folder is a folder");
    };
    assert_eq!(folder_title, "Nested");
    assert_eq!(copy_children.len(), 2);
    assert_ne!(copy_children[0].as_str(), LINK);
    let BookmarkNode::Url {
        title,
        url,
        favicon,
        added_at,
        ..
    } = tree.get(copy_children[0].as_str()).unwrap()
    else {
        panic!("the copied link stays a link");
    };
    assert_eq!(title, "Example");
    assert_eq!(url, "https://example.test/");
    assert_eq!(favicon.as_deref(), Some("data:image/png;base64,AA=="));
    assert_eq!(*added_at, 3);
    let BookmarkNode::Folder {
        children: inner_children,
        ..
    } = tree.get(copy_children[1].as_str()).unwrap()
    else {
        panic!("the nested folder is copied as a folder");
    };
    assert_eq!(inner_children.len(), 1);
    assert_ne!(inner_children[0].as_str(), DEEP);
    let BookmarkNode::Url { url: deep_url, .. } = tree.get(inner_children[0].as_str()).unwrap()
    else {
        panic!("the deep bookmark stays a link");
    };
    assert_eq!(deep_url, "https://deep.test/");

    let home_bar = w.state.bookmarks_of(&home).unwrap().bar();
    assert_eq!(
        w.state
            .bookmarks_of(&home)
            .unwrap()
            .children(home_bar.as_str()),
        [BookmarkId::new(FOLDER)]
    );
    assert_eq!(
        children(&w, &home, FOLDER),
        vec![LINK.to_owned(), INNER.to_owned()]
    );

    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));
    let again = w.state.bookmarks_of(&work).unwrap();
    let bar = again.bar();
    let twice = again.children(bar.as_str()).to_vec();
    assert_eq!(
        twice.len(),
        2,
        "the clipboard keeps a copy for a second paste"
    );
    assert_ne!(twice[0], twice[1]);
    check_invariants(&w.state);
}

#[test]
fn copying_a_folder_copies_its_custom_look_to_the_new_folder_id() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = work_profile(&mut w);
    seed(&mut w);
    let look = FolderLook::new(Some("symbol:star.fill".into()), Some(GroupColor::Blue)).unwrap();
    w.act(Action::RememberFolderLooks {
        looks: vec![(BookmarkId::new(FOLDER), look.clone())],
    });
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Copy {
        profile: home,
        ids: vec![BookmarkId::new(FOLDER)],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));
    let copied = w.state.bookmarks_of(&work).unwrap();
    let id = copied.children(copied.bar().as_str())[0].clone();
    assert_ne!(id.as_str(), FOLDER);
    assert_eq!(w.state.folder_look(&id), Some(look));
}

#[test]
fn copying_publishes_the_transient_clipboard_state() {
    let mut w = World::new();
    let profile = w.default_profile();
    let bookmark = add(&mut w, &profile, "clipboard");
    let store = BrowserStore::in_memory(w.state, IdGen::with_launch("clipboard-store"));
    store
        .dispatch(Action::BookmarkClipboard(BookmarkClipboardCommand::Copy {
            profile,
            ids: vec![bookmark],
        }))
        .unwrap();
    assert!(store.snapshot().bookmark_clipboard.is_some());
}

#[test]
fn cutting_moves_the_original_ids_into_another_profile_once() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = work_profile(&mut w);
    seed(&mut w);
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![BookmarkId::new(FOLDER)],
    }));
    assert!(
        w.state.bookmarks_of(&home).unwrap().get(FOLDER).is_some(),
        "a cut leaves the bookmark where it is until it is pasted"
    );
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));

    let moved = w.state.bookmarks_of(&work).unwrap();
    assert_eq!(
        moved.children(moved.bar().as_str()),
        [BookmarkId::new(FOLDER)]
    );
    assert_eq!(moved.get(FOLDER).unwrap().parent(), Some(&moved.bar()));
    assert_eq!(
        moved.children(FOLDER),
        [BookmarkId::new(LINK), BookmarkId::new(INNER)]
    );
    assert!(moved.get(LINK).is_some() && moved.get(DEEP).is_some());

    let source = w.state.bookmarks_of(&home).unwrap();
    assert!(source.get(FOLDER).is_none());
    assert!(source.get(LINK).is_none() && source.get(DEEP).is_none());
    assert!(
        w.try_act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
            profile: work.clone(),
            parent: None,
            index: None,
        }))
        .is_err(),
        "a pasted cut empties the clipboard"
    );
    check_invariants(&w.state);
}

#[test]
fn cutting_a_folder_carries_its_custom_look_to_the_target_profile() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = work_profile(&mut w);
    seed(&mut w);
    let folder = BookmarkId::new(FOLDER);
    let look = FolderLook::new(Some("symbol:star.fill".into()), Some(GroupColor::Blue)).unwrap();
    w.act(Action::RememberFolderLooks {
        looks: vec![(folder.clone(), look.clone())],
    });
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![folder.clone()],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));

    let target_engine = w.state.engine_profile(&work);
    let source_engine = w.state.engine_profile(&home);
    assert_eq!(w.state.folder_look(&folder), Some(look));
    assert!(w.state.orphaned_folder_looks(&target_engine).is_empty());
    assert!(w.state.orphaned_folder_looks(&source_engine).is_empty());
}

#[test]
fn a_second_cut_replaces_the_first_and_the_first_stays_put() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = work_profile(&mut w);
    let first = add(&mut w, &home, "first");
    let second = add(&mut w, &home, "second");
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![first.clone()],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![second.clone()],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: work.clone(),
        parent: None,
        index: None,
    }));
    let source = w.state.bookmarks_of(&home).unwrap();
    assert!(source.get(first.as_str()).is_some());
    assert!(source.get(second.as_str()).is_none());
    assert!(
        w.state
            .bookmarks_of(&work)
            .unwrap()
            .get(second.as_str())
            .is_some()
    );
}

#[test]
fn a_cut_in_one_folder_inserts_at_the_shown_index() {
    let mut w = World::new();
    let home = w.default_profile();
    let a = add(&mut w, &home, "a");
    let b = add(&mut w, &home, "b");
    let c = add(&mut w, &home, "c");
    let bar = w.state.bookmarks_of(&home).unwrap().bar();
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![a.clone()],
    }));
    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
        profile: home.clone(),
        parent: Some(bar.clone()),
        index: Some(2),
    }));
    assert_eq!(
        w.state.bookmarks_of(&home).unwrap().children(bar.as_str()),
        [b, a, c]
    );
    check_invariants(&w.state);
}

#[test]
fn a_folder_cannot_be_pasted_into_itself_and_a_root_cannot_be_copied() {
    let mut w = World::new();
    let home = w.default_profile();
    seed(&mut w);
    let bar = w.state.bookmarks_of(&home).unwrap().bar();
    let other = w.state.bookmarks_of(&home).unwrap().other();
    assert!(
        w.try_act(Action::BookmarkClipboard(BookmarkClipboardCommand::Copy {
            profile: home.clone(),
            ids: vec![bar.clone(), other],
        }))
        .is_err()
    );
    assert!(w.state.bookmark_clipboard.is_none());

    w.act(Action::BookmarkClipboard(BookmarkClipboardCommand::Cut {
        profile: home.clone(),
        ids: vec![BookmarkId::new(FOLDER)],
    }));
    assert!(
        w.try_act(Action::BookmarkClipboard(BookmarkClipboardCommand::Paste {
            profile: home.clone(),
            parent: Some(BookmarkId::new(INNER)),
            index: None,
        }))
        .is_err()
    );
    assert!(w.state.bookmark_clipboard.is_some());
    assert_eq!(
        w.state
            .bookmarks_of(&home)
            .unwrap()
            .get(FOLDER)
            .unwrap()
            .parent(),
        Some(&bar)
    );
    check_invariants(&w.state);
}
