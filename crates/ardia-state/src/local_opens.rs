use std::cell::RefCell;

use serde_json::Value;
use url::Url;

use crate::json::Fields;
use crate::tabs::{Tab, TabSnapshot};

const OPENED_HERE: &str = "openedHere";

thread_local! {
    static OPENING: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Opening(usize);

impl Drop for Opening {
    fn drop(&mut self) {
        OPENING.with_borrow_mut(|opening| opening.truncate(self.0));
    }
}

pub fn opening_here<T>(files: &[String], open: impl FnOnce() -> T) -> T {
    let _until_opened = OPENING.with_borrow_mut(|opening| {
        let before = opening.len();
        opening.extend_from_slice(files);
        Opening(before)
    });
    open()
}

fn same_file(one: &str, other: &str) -> bool {
    let path = |address: &str| {
        let url = Url::parse(address).ok().filter(|u| u.scheme() == "file")?;
        url.to_file_path().ok()
    };
    path(one).is_some_and(|one| path(other) == Some(one))
}

fn take_address(url: &mut String, extra: &mut Fields, address: &str) {
    if extra.contains_key(OPENED_HERE) && !same_file(url, address) {
        extra.shift_remove(OPENED_HERE);
    }
    address.clone_into(url);
}

impl TabSnapshot {
    pub(crate) fn take_address(&mut self, address: &str) {
        take_address(&mut self.url, &mut self.extra, address);
    }
}

impl Tab {
    pub fn opened_here(&self) -> bool {
        let opened = self.extra.get(OPENED_HERE).and_then(Value::as_str);
        opened.is_some_and(|opened| same_file(opened, &self.url))
    }

    pub(crate) fn note_opening(&mut self, address: &str) {
        let here = |opening: &Vec<String>| opening.iter().any(|file| same_file(file, address));
        if OPENING.with_borrow(here) {
            self.extra
                .insert(OPENED_HERE.to_owned(), Value::from(address));
        } else if !same_file(&self.url, address) {
            self.extra.shift_remove(OPENED_HERE);
        }
    }

    pub(crate) fn take_address(&mut self, address: &str) {
        take_address(&mut self.url, &mut self.extra, address);
    }

    pub(crate) fn opened_here_field(&self, address: &str) -> Fields {
        let mut kept = Fields::new();
        if self.opened_here()
            && same_file(&self.url, address)
            && let Some(opened) = self.extra.get(OPENED_HERE)
        {
            kept.insert(OPENED_HERE.to_owned(), opened.clone());
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{Action, NewTab, PageUpdate};
    use crate::ids::IdGen;
    use crate::persistence::session::{LoadOptions, SessionData};
    use crate::windows::WindowKind;
    use crate::{BrowserState, BrowserStore, TabId, WindowId};

    const FILE: &str = "file:///C:/Users/ann/a%20b.pdf";
    const OTHER: &str = "file:///C:/Users/ann/other.pdf";

    fn browser() -> (BrowserStore, WindowId) {
        let state = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 1);
        let store = BrowserStore::in_memory(state, IdGen::with_launch("local-opens"));
        let window = store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some("https://example.com/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        (store, window)
    }

    fn open(store: &BrowserStore, window: &WindowId, url: &str) -> TabId {
        let tab = NewTab {
            url: Some(url.into()),
            ..NewTab::default()
        };
        let window = window.clone();
        let opened = store.dispatch(Action::NewTab { window, tab }).unwrap();
        opened.tab.unwrap()
    }

    fn opened_here(store: &BrowserStore, tab: &TabId) -> bool {
        store.snapshot().tabs[tab].opened_here()
    }

    fn loads(store: &BrowserStore, tab: &TabId, url: &str) {
        let update = PageUpdate {
            url: Some(url.into()),
            ..PageUpdate::default()
        };
        let tab = tab.clone();
        store.dispatch(Action::UpdatePage { tab, update }).unwrap();
    }

    #[test]
    fn only_a_file_named_while_it_opens_counts_as_opened_here() {
        let (store, window) = browser();
        let named = [FILE.to_owned()];
        let here = opening_here(&named, || open(&store, &window, FILE));
        let beside = opening_here(&named, || open(&store, &window, OTHER));
        let after = open(&store, &window, FILE);
        let web = "https://example.com/a".to_owned();
        let page = opening_here(std::slice::from_ref(&web), || open(&store, &window, &web));
        assert!(opened_here(&store, &here));
        assert!(!opened_here(&store, &beside));
        assert!(!opened_here(&store, &after));
        assert!(!opened_here(&store, &page));
    }

    #[test]
    fn a_tab_counts_only_while_it_shows_the_file_that_was_opened() {
        let (store, window) = browser();
        let tab = open(&store, &window, "https://example.com/start");
        let input = FILE.to_owned();
        let go = Action::Navigate {
            tab: tab.clone(),
            input,
        };
        opening_here(&[FILE.to_owned()], || store.dispatch(go)).unwrap();
        for (address, expected) in [
            (FILE, true),
            (OTHER, false),
            ("https://example.com/", false),
            ("file:///C:/Users/ann/a b.pdf#page=2", true),
        ] {
            loads(&store, &tab, address);
            assert_eq!(opened_here(&store, &tab), expected, "{address}");
        }
    }

    #[test]
    fn an_address_from_sync_or_a_pin_never_brings_back_what_was_opened() {
        let file_opened_then = |address: &str| {
            let (store, window) = browser();
            let tab = opening_here(&[FILE.to_owned()], || open(&store, &window, FILE));
            loads(&store, &tab, address);
            (store, tab)
        };
        let web = "https://example.com/";
        let (store, tab) = file_opened_then(web);
        let mut synced = (*store.snapshot().tabs[&tab]).clone();
        synced.replace_synced_url(FILE);
        assert_eq!(synced.url, FILE);
        assert!(!synced.opened_here());

        let (store, tab) = file_opened_then(FILE);
        let mut synced = (*store.snapshot().tabs[&tab]).clone();
        synced.replace_synced_url(FILE);
        assert!(synced.opened_here(), "the same address changes nothing");
        for address in [web, FILE] {
            synced.replace_synced_url(address);
            assert!(!synced.opened_here(), "{address}");
        }

        for (shown, kept) in [(web, web), (crate::tabs::BLANK_ADDRESS, FILE)] {
            let (store, tab) = file_opened_then(web);
            let mut next = (*store.snapshot()).clone();
            let mut pinned = (*next.tabs[&tab]).clone();
            shown.clone_into(&mut pinned.url);
            pinned.pin = Some(crate::model::TabPin::TILE);
            pinned.pinned_url = Some(FILE.to_owned());
            assert!(pinned.extra.contains_key(OPENED_HERE), "{shown}");
            let saved = serde_json::to_value(pinned.saved()).unwrap();
            let restored: Tab = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.url, kept);
            assert!(!restored.opened_here(), "saved while showing {shown}");
            let parked = pinned.snapshot();
            assert_eq!((parked.url.as_str(), parked.extra.len()), (kept, 0));
            let pinned = std::sync::Arc::new(pinned);
            std::sync::Arc::make_mut(&mut next.tabs).insert(tab.clone(), pinned);
            store.replace(next);
            let go_home = Action::ReturnToPinnedUrl { tab: tab.clone() };
            store.dispatch(go_home).unwrap();
            assert_eq!(store.snapshot().tabs[&tab].url, FILE);
            assert!(!opened_here(&store, &tab), "came back from {shown}");
        }

        let (store, tab) = file_opened_then(web);
        let wake = Action::Navigate {
            tab: tab.clone(),
            input: FILE.to_owned(),
        };
        store.dispatch(wake).unwrap();
        loads(&store, &tab, FILE);
        assert!(!opened_here(&store, &tab), "nobody named this file");
    }

    #[test]
    fn a_reopened_or_restored_tab_keeps_what_was_opened_and_gains_nothing() {
        for marked in [true, false] {
            let (store, window) = browser();
            let named = Vec::from_iter(marked.then(|| FILE.to_owned()));
            let tab = opening_here(&named, || open(&store, &window, FILE));
            let saved = serde_json::to_value(&*store.snapshot().tabs[&tab]).unwrap();
            let restored: Tab = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.opened_here(), marked);
            store
                .dispatch(Action::CloseTabs {
                    tabs: vec![tab],
                    last_closes_window: false,
                })
                .unwrap();
            store
                .dispatch(Action::ReopenClosed { window: None })
                .unwrap();
            let state = store.snapshot();
            let reopened = state.tabs.values().find(|tab| tab.url == FILE).unwrap();
            assert_eq!(reopened.opened_here(), marked);
        }
    }
}
