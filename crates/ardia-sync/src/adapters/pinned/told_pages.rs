use std::collections::{HashMap, HashSet};

use ardia_state::sync_engine::IndexMap;
use ardia_state::{BrowserState, ProfileId};
use serde_json::Value;

use super::{PIN_TAB, home_window, windows_home_first};
use crate::adapters::CycleContext;

const TITLE_REST_MS: i64 = 10 * 60_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Page {
    url: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Told {
    page: Page,
    titled_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Agreed,
    Held,
    Goes,
}

impl Told {
    fn next(told: Option<&Told>, here: &Page, shared: &Page, now: i64) -> Next {
        if here == shared {
            return Next::Agreed;
        }
        let Some(told) = told.filter(|told| told.page.url == here.url) else {
            return Next::Goes;
        };
        let rests = |at: i64| (at..at.saturating_add(TITLE_REST_MS)).contains(&now);
        let answered = told.page == *here || here.url != shared.url;
        if answered || told.titled_at.is_some_and(rests) {
            Next::Held
        } else {
            Next::Goes
        }
    }

    fn after(before: Option<&Told>, page: Page, sent_at: Option<i64>) -> Told {
        let same_page = before.filter(|told| told.page.url == page.url);
        Told {
            titled_at: same_page.and_then(|told| sent_at.or(told.titled_at)),
            page,
        }
    }
}

#[derive(Default)]
struct ToldPages(HashMap<String, Told>);

fn with_told<T>(
    cx: &CycleContext,
    profile: &ProfileId,
    prefix: &str,
    f: impl FnOnce(&mut HashMap<String, Told>) -> T,
) -> T {
    let slot = format!("told-pages:{prefix}{}", profile.as_str());
    f(&mut cx.memory.lock().slot::<ToldPages>(&slot).0)
}

pub(super) struct Outgoing {
    prefix: &'static str,
    now: i64,
    pages: HashMap<String, Page>,
}

pub(super) fn hold_told_pages(
    cx: &CycleContext,
    profile: &ProfileId,
    (prefix, title): (&'static str, &str),
    values: &mut IndexMap<String, Value>,
    base: &dyn Fn(&str) -> Option<Value>,
    now: i64,
) -> Outgoing {
    let page_of = |v: &Value| {
        let text = |field: &str| v.get(field).and_then(Value::as_str).unwrap_or_default();
        Page {
            url: text("u").to_owned(),
            title: text(title).to_owned(),
        }
    };
    let mut pages = HashMap::new();
    with_told(cx, profile, prefix, |told| {
        told.retain(|key, _| values.contains_key(key));
        for (key, value) in values.iter_mut().filter(|(k, _)| k.starts_with(prefix)) {
            let here = page_of(value);
            let Some(was) = base(key) else {
                pages.insert(key.clone(), here);
                continue;
            };
            let shared = page_of(&was);
            let group = value.get("g").filter(|g| !g.is_null());
            let moved = group != was.get("g").filter(|g| !g.is_null());
            let home_set = prefix == PIN_TAB && group.is_none() && here.url != shared.url;
            match Told::next(told.get(key), &here, &shared, now) {
                Next::Agreed => {
                    let agreed = Told::after(told.get(key), here, None);
                    told.insert(key.clone(), agreed);
                }
                Next::Held if !moved && !home_set => {
                    value["u"] = Value::String(shared.url);
                    value[title] = Value::String(shared.title);
                }
                Next::Held | Next::Goes => {
                    pages.insert(key.clone(), here);
                }
            }
        }
    });
    Outgoing { prefix, now, pages }
}

pub(super) fn forget_pages_sync_wrote(
    cx: &CycleContext,
    profile: &ProfileId,
    prefix: &str,
    before: &BrowserState,
    after: &BrowserState,
) {
    let home = (prefix == PIN_TAB).then(|| home_window(after, profile));
    let mut met = HashSet::new();
    let published = windows_home_first(after, home.flatten().as_ref())
        .into_iter()
        .flat_map(|w| w.tab_ids.clone())
        .filter_map(|id| after.tabs.get(&id))
        .filter(|t| t.profile_id == *profile && met.insert(t.pin_key().to_owned()));
    with_told(cx, profile, prefix, |told| {
        for tab in published {
            let was = before.tabs.get(&tab.id);
            if was.is_none_or(|was| was.url != tab.url || was.title != tab.title) {
                told.remove(&format!("{prefix}{}", tab.pin_key()));
            }
        }
    });
}

impl Outgoing {
    pub(super) fn sent(mut self, cx: &CycleContext, profile: &ProfileId, keys: &HashSet<String>) {
        with_told(cx, profile, self.prefix, |told| {
            for key in keys {
                if let Some(page) = self.pages.remove(key) {
                    let next = Told::after(told.get(key), page, Some(self.now));
                    told.insert(key.clone(), next);
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "told_pages_tests.rs"]
mod tests;
