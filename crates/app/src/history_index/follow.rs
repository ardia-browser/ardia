use std::sync::{Arc, Weak};
use std::time::Duration;

use browsing::history::stored_title;
use browsing::history_index::{canonical_url, is_url_indexable};
use serde_json::Value;
use state::{BrowserState, TabId};
use storage::full_text::{OwnedIndexDocument, Purge, Unchanged};

use super::host::{self, Place, Urgency};
use super::payload::{Capture, Order, chromium_script, parse_capture, webkit_script};
use crate::coordinator::AppCoordinator;
use crate::page_world::{PageWorld, open_world, promise_in_world};

const START_DELAY: Duration = Duration::from_millis(300);
const CHROMIUM_WAIT: Duration = Duration::from_secs(5 * 60);
const WEBKIT_WAIT: Duration = Duration::from_secs(2);
const ANSWER_GRACE: Duration = Duration::from_secs(5);
const WEBKIT_DEADLINE: Duration = Duration::from_secs(4);
const SHORTEST_POLL: Duration = Duration::from_secs(2);
const LONGEST_POLL: Duration = Duration::from_secs(60);

const MISS_WAIT: Duration = Duration::from_secs(10);
const MOST_MISSES: u32 = 4;
const MOST_WAITING_CAPTURES: usize = 8;

const WORLD: PageWorld = PageWorld {
    name: "ardia-history-index",
    deadline: Duration::from_millis(2500),
};

#[derive(Clone, Copy)]
enum Ended {
    Gone,
    Left,
}

enum Heard {
    Nothing,
    Capture(String),
    Gone,
}

fn same_origin(shown: &str, captured: &str) -> bool {
    let (Ok(shown), Ok(captured)) = (url::Url::parse(shown), url::Url::parse(captured)) else {
        return false;
    };
    shown.origin().is_tuple() && shown.origin() == captured.origin()
}

fn in_history(state: &BrowserState, tab: &state::tabs::Tab, url: &str) -> bool {
    state.history_of(&tab.profile_id).is_some_and(|history| {
        history.get(url).is_some()
            || (canonical_url(&tab.url) == url && history.get(&tab.url).is_some())
    })
}

impl AppCoordinator {
    pub(crate) fn stop_following_history_pages(&self, tabs: &[TabId]) {
        let mut host = self.history_index.lock();
        for tab in tabs {
            host.follows.remove(tab);
        }
    }

    pub(crate) fn follow_shown_history_pages(&self) {
        if !self.history_index.lock().enabled() {
            return;
        }
        let shown: Vec<TabId> = self
            .bridge
            .lock()
            .lifecycle
            .on_screen_now()
            .iter()
            .cloned()
            .collect();
        for tab in shown {
            if !self.history_index.lock().follows.contains_key(&tab) {
                self.follow_history_page(&tab);
            }
        }
    }

    pub(crate) fn follow_moved_history_page(&self, tab: &TabId) {
        if !self.history_index.lock().enabled() {
            return;
        }
        let listening = self.history_index.lock().follows.contains_key(tab);
        if !listening && self.is_on_screen(tab) {
            self.follow_history_page(tab);
        }
    }

    fn follow_history_page(&self, tab: &TabId) {
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        let follow = {
            let mut host = self.history_index.lock();
            if !host.enabled()
                || !is_url_indexable(&listed.url, listed.is_incognito(), &host.policy.rules)
            {
                host.follows.remove(tab);
                return;
            }
            host.next_follow += 1;
            let follow = host.next_follow;
            host.follows.insert(tab.clone(), follow);
            follow
        };
        let (me, tab) = (self.weak(), tab.clone());
        self.spawn_under(crate::counted::token(), async move {
            let _ = crate::counted::sleep_under("history-index", START_DELAY).await;
            let ended = listen(&me, &tab, follow).await;
            let Some(app) = me.upgrade() else {
                return;
            };
            let place = {
                let mut host = app.history_index.lock();
                if host.follows.get(&tab) == Some(&follow) {
                    host.follows.remove(&tab);
                }
                let followed = host.follows.contains_key(&tab);
                host.collectors.get(&tab).copied().filter(|_| !followed)
            };
            if let Some(place) = place {
                app.tell_history_page(&tab, place, Order::Pause);
            }
            let misses = match ended {
                Ended::Gone => app.missed_history_page(&tab),
                Ended::Left => MOST_MISSES,
            };
            drop(app);
            if misses < MOST_MISSES {
                let _ = crate::counted::sleep_under("history-index", MISS_WAIT * misses).await;
                if let Some(app) = me.upgrade() {
                    app.follow_moved_history_page(&tab);
                }
            }
        });
    }

    fn missed_history_page(&self, tab: &TabId) -> u32 {
        let mut host = self.history_index.lock();
        let misses = host.misses.entry(tab.clone()).or_default();
        *misses = misses.saturating_add(1);
        *misses
    }

    fn still_follows(&self, tab: &TabId, follow: u64) -> bool {
        let state = self.store.snapshot();
        let host = self.history_index.lock();
        host.follows.get(tab) == Some(&follow)
            && state.tab(tab.as_str()).is_some_and(|listed| {
                is_url_indexable(&listed.url, listed.is_incognito(), &host.policy.rules)
            })
    }

    fn is_on_screen(&self, tab: &TabId) -> bool {
        self.bridge.lock().lifecycle.on_screen_now().contains(tab)
    }

    pub(super) fn store_history_capture(&self, tab: &TabId, raw: String, unchanged: Unchanged) {
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        {
            let mut host = self.history_index.lock();
            if host.captures.len() >= MOST_WAITING_CAPTURES
                && let Some(at) = host.captures.iter().position(|heard| !heard.revokes())
            {
                host.captures.remove(at);
                telemetry::counts::count("history_index_queue_drops");
            }
            let capture = host::Heard {
                tab: tab.clone(),
                profile: listed.profile_id.clone(),
                unchanged,
                raw,
            };
            host.captures.push_back(capture);
            if std::mem::replace(&mut host.storing, true) {
                return;
            }
        }
        let me = self.weak();
        let started = crate::counted::utility_under(
            "ardia-history-capture",
            crate::counted::token(),
            move || {
                let _claim = crate::if_it_crashes::IfItCrashes(|| {
                    if let Some(app) = me.upgrade() {
                        app.history_index.lock().storing = false;
                    }
                });
                while let Some(app) = me.upgrade() {
                    let Some(heard) = app.next_history_capture() else {
                        return;
                    };
                    if let Some(capture) = parse_capture(&heard.raw) {
                        app.index_capture(&heard, &capture);
                    }
                }
            },
        );
        if started.is_err() {
            self.history_index.lock().storing = false;
        }
    }

    fn next_history_capture(&self) -> Option<host::Heard> {
        let mut host = self.history_index.lock();
        let next = host.captures.pop_front();
        host.storing = next.is_some();
        next
    }

    pub(super) fn index_capture(&self, heard: &host::Heard, capture: &Capture) {
        let rules = Arc::clone(&self.history_index.lock().policy.rules);
        let unchanged = heard.unchanged.clone();
        let state = self.store.snapshot();
        let listed = state.tab(heard.tab.as_str());
        let Some(listed) = listed.filter(|listed| listed.profile_id == heard.profile) else {
            return;
        };
        let now = state::store::now_ms();
        let profile = state.engine_profile(&listed.profile_id);
        let admitted = |url: &str| {
            same_origin(&listed.url, url)
                && is_url_indexable(url, listed.is_incognito(), &rules)
                && in_history(&state, listed, canonical_url(url))
        };
        let revoked: Vec<String> = capture
            .revoked
            .iter()
            .filter(|url| same_origin(&listed.url, url) && !listed.is_incognito())
            .cloned()
            .collect();
        let mut docs = Vec::new();
        for page in capture.pages.iter().filter(|page| admitted(&page.url)) {
            let title = stored_title(&page.title);
            docs.push(OwnedIndexDocument {
                profile: profile.clone(),
                url: canonical_url(&page.url).to_owned(),
                source: None,
                title: if title.is_empty() && canonical_url(&listed.url) == page.url {
                    stored_title(&listed.title)
                } else {
                    title
                },
                text: page.text(&rules),
                visited_ms: now,
                keep_earlier: page.keep,
            });
        }
        for item in &capture.items {
            if !admitted(&item.source)
                || !same_origin(&listed.url, &item.url)
                || !is_url_indexable(&item.url, false, &rules)
            {
                continue;
            }
            docs.push(OwnedIndexDocument {
                profile: profile.clone(),
                url: canonical_url(&item.url).to_owned(),
                source: Some(canonical_url(&item.source).to_owned()),
                title: stored_title(&item.title),
                text: item.text(&rules),
                visited_ms: now,
                keep_earlier: false,
            });
        }
        if !docs.is_empty() && unchanged.holds() {
            self.store_history_docs(docs, unchanged);
        }
        if !revoked.is_empty() {
            drop(self.purge_history_index(Purge::Urls {
                profile,
                urls: revoked,
                since_ms: capture.since.min(now),
            }));
        }
    }

    fn store_history_docs(&self, docs: Vec<OwnedIndexDocument>, unchanged: Unchanged) {
        self.with_history_index(
            Urgency::Routine,
            Box::new(move |worker| {
                if worker.is_some_and(|worker| !worker.try_index_all(docs, &unchanged)) {
                    telemetry::counts::count("history_index_queue_drops");
                }
            }),
        );
    }

    fn tell_history_page(&self, tab: &TabId, place: Place, order: Order) {
        match place {
            Place::Chromium(engine_tab, world) => {
                if let Some(engine) = self.engine() {
                    drop(promise_in_world(
                        engine.as_ref(),
                        engine_tab,
                        world,
                        &order.chromium(),
                        WORLD.deadline,
                    ));
                }
            }
            Place::WebKit if crate::webkit::page::has(tab) => {
                drop(self.evaluate_page_within(tab, &order.webkit(), WEBKIT_DEADLINE));
            }
            Place::WebKit => {}
        }
    }

    pub(super) fn silence_history_pages(&self) {
        let collectors = std::mem::take(&mut self.history_index.lock().collectors);
        for (tab, place) in collectors {
            self.tell_history_page(&tab, place, Order::Stop);
        }
    }
}

async fn listen(me: &Weak<AppCoordinator>, tab: &TabId, follow: u64) -> Ended {
    let mut pause = SHORTEST_POLL;
    loop {
        let Some(app) = me.upgrade() else {
            return Ended::Left;
        };
        if !app.still_follows(tab, follow) || !app.is_on_screen(tab) {
            return Ended::Left;
        }
        let webkit = crate::webkit::page::has(tab);
        let unchanged = app.history_index.lock().deletions.since_now();
        drop(app);
        let heard = if webkit {
            ask_webkit(me, tab, unchanged.seen()).await
        } else {
            ask_chromium(me, tab, follow, unchanged.seen()).await
        };
        let Some(app) = me.upgrade() else {
            return Ended::Left;
        };
        if matches!(heard, Heard::Gone) {
            return if app.still_follows(tab, follow) {
                Ended::Gone
            } else {
                Ended::Left
            };
        }
        app.history_index.lock().misses.remove(tab);
        let quiet = matches!(heard, Heard::Nothing);
        if let Heard::Capture(raw) = heard
            && app.still_follows(tab, follow)
        {
            app.store_history_capture(tab, raw, unchanged);
        }
        if !app.is_on_screen(tab) {
            return Ended::Left;
        }
        drop(app);
        pause = match (webkit, quiet) {
            (false, _) => START_DELAY,
            (true, true) => (pause * 2).min(LONGEST_POLL),
            (true, false) => SHORTEST_POLL,
        };
        let _ = crate::counted::sleep_under("history-index", pause).await;
    }
}

fn heard(answer: Option<&Value>) -> Heard {
    match answer.and_then(Value::as_str) {
        Some("{}") => Heard::Nothing,
        Some(raw) => Heard::Capture(raw.to_owned()),
        None => Heard::Gone,
    }
}

async fn ask_webkit(me: &Weak<AppCoordinator>, tab: &TabId, deletions: u64) -> Heard {
    let Some(reply) = me.upgrade().map(|app| {
        let mut host = app.history_index.lock();
        host.collectors.insert(tab.clone(), Place::WebKit);
        drop(host);
        app.evaluate_page_within(
            tab,
            &webkit_script(WEBKIT_WAIT.as_millis() as u64, deletions),
            WEBKIT_DEADLINE,
        )
    }) else {
        return Heard::Gone;
    };
    match reply.await {
        Some(Value::Object(found)) if found.is_empty() => Heard::Nothing,
        Some(found @ Value::Object(_)) => Heard::Capture(found.to_string()),
        _ => Heard::Gone,
    }
}

async fn ask_chromium(
    me: &Weak<AppCoordinator>,
    tab: &TabId,
    follow: u64,
    deletions: u64,
) -> Heard {
    for _ in 0..2 {
        let Some((engine, engine_tab, known)) = me.upgrade().and_then(|app| {
            let engine_tab = app.engine_tab(tab)?;
            let known = app.history_index.lock().collectors.get(tab).copied();
            Some((app.engine()?, engine_tab, known))
        }) else {
            return Heard::Gone;
        };
        let known = match known {
            Some(Place::Chromium(owner, world)) if owner == engine_tab => Some(world),
            _ => None,
        };
        let reused = known.is_some();
        let world = match known {
            Some(world) => world,
            None => match open_world(engine.as_ref(), engine_tab, WORLD).await {
                Some(world) => world,
                None => return Heard::Gone,
            },
        };
        {
            let app = me.upgrade().filter(|app| app.still_follows(tab, follow));
            let Some(app) = app else {
                return Heard::Gone;
            };
            let mut host = app.history_index.lock();
            let place = Place::Chromium(engine_tab, world);
            host.collectors.insert(tab.clone(), place);
        }
        let script = chromium_script(CHROMIUM_WAIT.as_millis() as u64, deletions);
        let wait = CHROMIUM_WAIT + ANSWER_GRACE;
        let reply = promise_in_world(engine.as_ref(), engine_tab, world, &script, wait);
        drop(engine);
        if let Ok(answer) = reply.await {
            return heard(answer.pointer("/result/value"));
        }
        if let Some(app) = me.upgrade() {
            app.history_index.lock().collectors.remove(tab);
        }
        if !reused {
            return Heard::Gone;
        }
    }
    Heard::Gone
}
