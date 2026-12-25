use std::collections::HashSet;
use std::sync::Arc;

use ardia_browsing_core::history_index::{
    FullTextHit, canonical_url, host_matches_domain, is_url_indexable, parse_full_text_query,
    retention_cutoff_ms, url_host,
};
use ardia_state::settings::Settings;
use ardia_state::{ProfileId, TabId};
use ardia_storage::full_text::{
    DEFAULT_QUEUE_CAPACITY, FullTextStore, FullTextWorker, OwnedIndexDocument,
};
use futures::channel::oneshot;
use parking_lot::Mutex;

use crate::coordinator::AppCoordinator;
use crate::page_world::evaluate_in_world;

mod support;
pub use support::{
    CAPTURE_DEADLINE, CAPTURE_IDLE_DELAY, DB_FILE_NAME, ExtractedPage, HistoryIndexHost,
    KEY_ACCOUNT, chromium_extract_script, db_path, load_or_create_master_key, parse_extracted_page,
    webkit_extract_script,
};
use support::{
    DeferredPurge, HISTORY_INDEX_WORLD, MAX_OPENING_DOCS, finish_wipe_worker, replay_purges,
};

impl AppCoordinator {
    fn history_namespace(&self, profile: &ProfileId) -> String {
        self.store.snapshot().engine_profile(profile)
    }

    pub(crate) fn sync_history_index_settings(&self, settings: &Settings) {
        let enabled = settings.history_full_text_enabled;
        let retention = settings.history_full_text_retention_days;
        let excluded: HashSet<String> = settings
            .history_full_text_excluded_sites
            .iter()
            .cloned()
            .collect();
        let data_dir = self.config.data_dir.clone();
        let scratch = self.config.scratch;

        let mut wipe_worker: Option<Arc<FullTextWorker>> = None;
        let mut wipe_disk = false;
        let mut need_open: Option<u64> = None;
        let mut newly_excluded: Vec<String> = Vec::new();
        let mut prune_now: Option<(Arc<FullTextWorker>, u32)> = None;
        let mut purge_worker: Option<Arc<FullTextWorker>> = None;
        let io_gate: Arc<Mutex<()>>;

        {
            let mut host = self.history_index.lock();
            io_gate = Arc::clone(&host.io_gate);
            if !enabled {
                let was_on = host.enabled || host.worker.is_some() || host.opening;
                host.enabled = false;
                host.opening = false;
                host.capture_generations.clear();
                host.opening_docs.clear();
                host.opening_purges.clear();
                host.retention_days = retention;
                host.excluded_sites = excluded;
                if was_on {
                    host.epoch = host.epoch.wrapping_add(1);
                    host.wipe_pending = true;
                    if let Some(worker) = host.worker.take() {
                        wipe_worker = Some(worker);
                    } else {
                        wipe_disk = true;
                    }
                }
            } else {
                let retention_tightened = host.enabled && retention < host.retention_days;
                for site in &excluded {
                    if !host.excluded_sites.contains(site) {
                        newly_excluded.push(site.clone());
                    }
                }
                host.enabled = true;
                host.retention_days = retention;
                host.excluded_sites = excluded;
                if !newly_excluded.is_empty() {
                    host.capture_generations.clear();
                    host.opening_docs.retain(|doc| {
                        url_host(&doc.url).is_none_or(|h| {
                            !newly_excluded
                                .iter()
                                .any(|domain| host_matches_domain(&h, domain))
                        })
                    });
                }
                if retention_tightened {
                    let cutoff = retention_cutoff_ms(ardia_state::store::now_ms(), retention);
                    host.opening_docs.retain(|doc| doc.visited_ms >= cutoff);
                }
                if let Some(worker) = host.worker.as_ref() {
                    if !newly_excluded.is_empty() {
                        purge_worker = Some(Arc::clone(worker));
                    }
                    if retention_tightened {
                        prune_now = Some((Arc::clone(worker), retention));
                    }
                } else if !host.opening && data_dir.is_some() {
                    host.opening = true;
                    host.epoch = host.epoch.wrapping_add(1);
                    need_open = Some(host.epoch);
                }
            }
        }

        if let Some(worker) = wipe_worker {
            let me = self.weak();
            let _ = crate::counted::utility_under(
                "ardia-history-index-wipe",
                crate::counted::token(),
                move || {
                    let _io = io_gate.lock();
                    let should_wipe = me
                        .upgrade()
                        .is_none_or(|app| app.history_index.lock().wipe_pending);
                    if should_wipe {
                        finish_wipe_worker(worker, data_dir.as_deref());
                        if let Some(app) = me.upgrade() {
                            app.history_index.lock().wipe_pending = false;
                        }
                    }
                },
            );
            return;
        }
        if wipe_disk && let Some(dir) = data_dir {
            let me = self.weak();
            let _ = crate::counted::utility_under(
                "ardia-history-index-wipe",
                crate::counted::token(),
                move || {
                    let _io = io_gate.lock();
                    let should_wipe = me
                        .upgrade()
                        .is_none_or(|app| app.history_index.lock().wipe_pending);
                    if should_wipe {
                        let _ = FullTextStore::wipe(&db_path(&dir));
                        if let Some(app) = me.upgrade() {
                            app.history_index.lock().wipe_pending = false;
                        }
                    }
                },
            );
            return;
        }
        if let Some(worker) = purge_worker {
            for site in newly_excluded {
                let _ = worker.purge_site(site);
            }
        }
        if let Some((worker, days)) = prune_now {
            let _ = worker.prune_expired(days, ardia_state::store::now_ms());
        }
        if let (Some(epoch), Some(dir)) = (need_open, data_dir) {
            let me = self.weak();
            if crate::counted::utility_under(
                "ardia-history-index-open",
                crate::counted::token(),
                move || {
                    let _io = io_gate.lock();
                    let Some(app) = me.upgrade() else {
                        return;
                    };
                    let (still_current, must_wipe) = {
                        let host = app.history_index.lock();
                        (host.enabled && host.epoch == epoch, host.wipe_pending)
                    };
                    if !still_current {
                        return;
                    }
                    let path = db_path(&dir);
                    if must_wipe {
                        let _ = FullTextStore::wipe(&path);
                        app.history_index.lock().wipe_pending = false;
                    }
                    let Some(key) = load_or_create_master_key(Some(&dir), scratch) else {
                        app.finish_history_index_open(epoch, None);
                        return;
                    };
                    let worker = FullTextWorker::spawn(path.clone(), *key, DEFAULT_QUEUE_CAPACITY)
                        .or_else(|_| {
                            let _ = FullTextStore::wipe(&path);
                            FullTextWorker::spawn(path, *key, DEFAULT_QUEUE_CAPACITY)
                        })
                        .ok()
                        .map(Arc::new);
                    app.finish_history_index_open(epoch, worker);
                },
            )
            .is_err()
            {
                self.finish_history_index_open(epoch, None);
            }
        }
    }

    fn finish_history_index_open(&self, epoch: u64, worker: Option<Arc<FullTextWorker>>) {
        let Some(worker) = worker else {
            let mut host = self.history_index.lock();
            if host.epoch == epoch {
                host.opening = false;
                host.opening_docs.clear();
            }
            return;
        };
        let (days, excluded, purges, docs) = {
            let mut host = self.history_index.lock();
            if host.epoch != epoch || !host.enabled {
                return;
            }
            (
                host.retention_days,
                host.excluded_sites.iter().cloned().collect::<Vec<_>>(),
                std::mem::take(&mut host.opening_purges),
                std::mem::take(&mut host.opening_docs),
            )
        };
        let now = ardia_state::store::now_ms();
        let _ = worker.prune_expired(days, now);
        for site in &excluded {
            let _ = worker.purge_site(site.clone());
        }
        replay_purges(&worker, purges);
        for doc in docs {
            if is_url_indexable(&doc.url, false, &excluded) {
                let _ = worker.try_index(doc);
            }
        }
        {
            let mut host = self.history_index.lock();
            if host.epoch != epoch || !host.enabled {
                return;
            }
            let purges = std::mem::take(&mut host.opening_purges);
            let docs = std::mem::take(&mut host.opening_docs);
            let excluded: Vec<String> = host.excluded_sites.iter().cloned().collect();
            let _ = worker.prune_expired(host.retention_days, ardia_state::store::now_ms());
            for site in &excluded {
                let _ = worker.purge_site(site.clone());
            }
            replay_purges(&worker, purges);
            for doc in docs {
                if is_url_indexable(&doc.url, false, &excluded) {
                    let _ = worker.try_index(doc);
                }
            }
            host.opening = false;
            host.worker = Some(Arc::clone(&worker));
        }
        self.wake();
    }

    pub(crate) fn cancel_history_index_captures(&self, tabs: &[TabId]) {
        if tabs.is_empty() {
            return;
        }
        let mut host = self.history_index.lock();
        for tab in tabs {
            host.capture_generations.remove(tab);
        }
    }

    pub(crate) fn schedule_history_index_capture(&self, tab: TabId) {
        let state = self.store.snapshot();
        if !state.settings.history_full_text_enabled {
            return;
        }
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !is_url_indexable(
            &listed.url,
            listed.is_incognito(),
            &state.settings.history_full_text_excluded_sites,
        ) {
            return;
        }
        let expected_profile = listed.profile_id.clone();
        let expected_url = listed.url.clone();
        let generation = {
            let mut host = self.history_index.lock();
            if !host.enabled {
                return;
            }
            host.next_capture = host.next_capture.wrapping_add(1);
            let gen_id = host.next_capture;
            host.capture_generations.insert(tab.clone(), gen_id);
            gen_id
        };
        let me = self.weak();
        self.spawn_under(crate::counted::token(), async move {
            let _ = crate::counted::sleep_under("history-index", CAPTURE_IDLE_DELAY).await;
            let Some(me) = me.upgrade() else {
                return;
            };
            me.run_history_index_capture(tab, expected_profile, expected_url, generation)
                .await;
        });
    }

    async fn run_history_index_capture(
        &self,
        tab: TabId,
        expected_profile: ProfileId,
        expected_url: String,
        generation: u64,
    ) {
        let still_current = {
            let host = self.history_index.lock();
            host.enabled && host.capture_generations.get(&tab).copied() == Some(generation)
        };
        if !still_current {
            return;
        }
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return;
        };
        if !state.settings.history_full_text_enabled
            || listed.profile_id != expected_profile
            || listed.url != expected_url
            || !is_url_indexable(
                &listed.url,
                listed.is_incognito(),
                &state.settings.history_full_text_excluded_sites,
            )
        {
            return;
        }
        let raw = if crate::webkit::page::has(&tab) {
            self.evaluate_page_within(&tab, &webkit_extract_script(), CAPTURE_DEADLINE)
                .await
        } else {
            let (Some(engine), Some(engine_tab)) = (self.engine(), self.engine_tab(&tab)) else {
                return;
            };
            let (value, _) = evaluate_in_world(
                engine.as_ref(),
                engine_tab,
                None,
                HISTORY_INDEX_WORLD,
                &chromium_extract_script(),
            )
            .await;
            value
        };
        let Some(extracted) = raw.as_ref().and_then(parse_extracted_page) else {
            return;
        };
        let fresh_state = self.store.snapshot();
        let Some(fresh_tab) = fresh_state.tab(tab.as_str()) else {
            return;
        };
        if !fresh_state.settings.history_full_text_enabled
            || fresh_tab.profile_id != expected_profile
            || fresh_tab.url != expected_url
            || !is_url_indexable(
                &fresh_tab.url,
                fresh_tab.is_incognito(),
                &fresh_state.settings.history_full_text_excluded_sites,
            )
        {
            return;
        }
        let still_in_history =
            fresh_state
                .history_of(&fresh_tab.profile_id)
                .is_some_and(|history| {
                    history.get(&expected_url).is_some()
                        || history.get(canonical_url(&expected_url)).is_some()
                });
        if !still_in_history {
            return;
        }
        let now = ardia_state::store::now_ms();
        let title = if extracted.title.is_empty() {
            fresh_tab.title.clone()
        } else {
            extracted.title
        };
        let doc = OwnedIndexDocument {
            profile: fresh_state.engine_profile(&fresh_tab.profile_id),
            url: expected_url,
            title,
            body: extracted.text,
            visited_ms: now,
            retention_days: fresh_state.settings.history_full_text_retention_days,
            now_ms: now,
        };
        let dropped = {
            let mut host = self.history_index.lock();
            if !host.enabled || host.capture_generations.get(&tab).copied() != Some(generation) {
                return;
            }
            host.capture_generations.remove(&tab);
            match host.worker.as_ref() {
                Some(worker) => !worker.try_index(doc),
                None => {
                    if host.opening && host.opening_docs.len() < MAX_OPENING_DOCS {
                        host.opening_docs.push(doc);
                    }
                    false
                }
            }
        };
        if dropped {
            ardia_telemetry::counts::count("history_index_queue_drops");
        }
    }

    pub(crate) fn purge_history_index_urls(&self, profile: &ProfileId, urls: &[String]) {
        if profile.is_incognito() || urls.is_empty() {
            return;
        }
        let ns = self.history_namespace(profile);
        let targets: HashSet<String> = urls
            .iter()
            .map(|url| canonical_url(url).to_owned())
            .collect();
        let worker = {
            let mut host = self.history_index.lock();
            host.capture_generations.clear();
            host.opening_docs
                .retain(|doc| !(doc.profile == ns && targets.contains(canonical_url(&doc.url))));
            match host.worker.clone() {
                Some(worker) => Some(worker),
                None => {
                    if host.opening || host.enabled {
                        host.opening_purges.push(DeferredPurge::Urls {
                            profile: ns.clone(),
                            urls: urls.to_vec(),
                        });
                    }
                    None
                }
            }
        };
        if let Some(worker) = worker {
            let _ = worker.purge_urls(ns, urls.to_vec());
        }
    }

    pub(crate) fn purge_history_index_range(
        &self,
        profile: &ProfileId,
        since_ms: Option<i64>,
        until_ms: i64,
        affected_urls: &[String],
    ) -> oneshot::Receiver<bool> {
        let (answer, reply) = oneshot::channel();
        if profile.is_incognito() {
            let _ = answer.send(true);
            return reply;
        }
        let ns = self.history_namespace(profile);
        let targets: HashSet<String> = affected_urls
            .iter()
            .map(|url| canonical_url(url).to_owned())
            .collect();
        let (worker, deferred) = {
            let mut host = self.history_index.lock();
            host.capture_generations.clear();
            host.opening_docs.retain(|doc| {
                if doc.profile != ns {
                    return true;
                }
                if targets.contains(canonical_url(&doc.url)) {
                    return false;
                }
                match since_ms {
                    Some(since) => !(doc.visited_ms >= since && doc.visited_ms <= until_ms),
                    None => false,
                }
            });
            match host.worker.clone() {
                Some(worker) => (Some(worker), false),
                None => {
                    let defer = host.opening || host.enabled;
                    if defer {
                        host.opening_purges.push(DeferredPurge::Range {
                            profile: ns.clone(),
                            since_ms,
                            until_ms,
                        });
                        if !affected_urls.is_empty() {
                            host.opening_purges.push(DeferredPurge::Urls {
                                profile: ns.clone(),
                                urls: affected_urls.to_vec(),
                            });
                        }
                    }
                    (None, defer)
                }
            }
        };
        let Some(worker) = worker else {
            let _ = answer.send(!deferred);
            return reply;
        };
        let rx_range = worker.purge_range(ns.clone(), since_ms, until_ms);
        let rx_urls =
            (!affected_urls.is_empty()).then(|| worker.purge_urls(ns, affected_urls.to_vec()));
        let wake = self.weak();
        if crate::counted::utility_under(
            "ardia-history-index-purge",
            crate::counted::token(),
            move || {
                let range_ok = rx_range.recv().is_ok_and(|res| res.is_ok());
                let urls_ok = rx_urls.is_none_or(|rx| rx.recv().is_ok_and(|res| res.is_ok()));
                let _ = answer.send(range_ok && urls_ok);
                if let Some(app) = wake.upgrade() {
                    app.wake();
                }
            },
        )
        .is_err()
        {
            return reply;
        }
        reply
    }

    pub(crate) fn purge_history_index_profile(&self, profile: &ProfileId, ns: String) {
        if profile.is_incognito() {
            return;
        }
        let state = self.store.snapshot();
        let shared = state
            .profiles
            .keys()
            .any(|id| id != profile && state.engine_profile(id) == ns);
        if shared {
            return;
        }
        let worker = {
            let mut host = self.history_index.lock();
            host.capture_generations.clear();
            host.opening_docs.retain(|doc| doc.profile != ns);
            match host.worker.clone() {
                Some(worker) => Some(worker),
                None => {
                    if host.opening || host.enabled {
                        host.opening_purges.push(DeferredPurge::Profile(ns.clone()));
                    }
                    None
                }
            }
        };
        if let Some(worker) = worker {
            let _ = worker.purge_profile(ns);
        }
    }

    pub fn search_full_text_history(
        &self,
        profile: ProfileId,
        query: String,
        limit: usize,
    ) -> oneshot::Receiver<Option<Vec<FullTextHit>>> {
        let (answer, reply) = oneshot::channel();
        if profile.is_incognito() || limit == 0 {
            let _ = answer.send(Some(Vec::new()));
            return reply;
        }
        let ns = self.history_namespace(&profile);
        let parsed = parse_full_text_query(&query);
        let (worker, epoch, retention_days) = {
            let host = self.history_index.lock();
            (host.worker.clone(), host.epoch, host.retention_days)
        };
        let Some(worker) = worker else {
            let _ = answer.send(None);
            return reply;
        };
        let now = ardia_state::store::now_ms();
        let _ = worker.prune_expired(retention_days, now);
        let cutoff = retention_cutoff_ms(now, retention_days);
        let rx = worker.search(ns, parsed, limit);
        let wake = self.weak();
        if crate::counted::utility_under(
            "ardia-history-index-search",
            crate::counted::token(),
            move || {
                let result = rx.recv().ok().and_then(Result::ok).and_then(|mut hits| {
                    if let Some(app) = wake.upgrade() {
                        let (enabled, current_epoch, excluded) = {
                            let host = app.history_index.lock();
                            let sites: Vec<String> = host.excluded_sites.iter().cloned().collect();
                            (host.enabled, host.epoch, sites)
                        };
                        if current_epoch != epoch {
                            return None;
                        }
                        if !enabled {
                            hits.clear();
                        } else {
                            hits.retain(|hit| {
                                hit.visited_ms >= cutoff
                                    && (excluded.is_empty()
                                        || is_url_indexable(&hit.url, false, &excluded))
                            });
                        }
                    } else {
                        hits.retain(|hit| hit.visited_ms >= cutoff);
                    }
                    Some(hits)
                });
                let _ = answer.send(result);
                if let Some(app) = wake.upgrade() {
                    app.wake();
                }
            },
        )
        .is_err()
        {
            return reply;
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::support::MAX_RAW_PAYLOAD_BYTES;
    use super::*;
    use ardia_browsing_core::history_index::MAX_INDEXED_TEXT_BYTES;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn untrusted_extract_payloads_are_validated_and_capped() {
        assert_eq!(parse_extracted_page(&json!({"skip": true})), None);
        assert_eq!(
            parse_extracted_page(&json!({"skip": false, "title": "", "text": "   "})),
            None
        );
        assert_eq!(parse_extracted_page(&json!("not json")), None);
        let huge = "x".repeat(MAX_RAW_PAYLOAD_BYTES + 10);
        assert_eq!(
            parse_extracted_page(&json!({"skip": false, "title": "A", "text": huge})),
            None
        );
        let ok = parse_extracted_page(&json!(
            json!({"skip": false, "title": "Hello\0World", "text": "  Line 1\n\tLine 2  "})
                .to_string()
        ))
        .expect("valid extract");
        assert_eq!(ok.title, "HelloWorld");
        assert_eq!(ok.text, "Line 1 Line 2");
        assert!(ok.text.len() <= MAX_INDEXED_TEXT_BYTES);
    }

    #[test]
    fn webkit_extract_script_satisfies_page_script_guard() {
        let script = webkit_extract_script();
        assert!(crate::page_script::posts_its_result(&script));
        assert!(crate::page_script::posts_only_strings(&script));
    }

    #[test]
    fn master_key_round_trips_in_isolated_store() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_create_master_key(Some(dir.path()), true).expect("created key");
        let second = load_or_create_master_key(Some(dir.path()), true).expect("reloaded key");
        assert_eq!(*first, *second);
    }

    #[test]
    fn coordinator_enables_indexes_searches_excludes_and_wipes() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("ft-test"),
        ));
        let engine: Arc<dyn ardia_engine::BrowserEngine> =
            Arc::new(ardia_engine::MockBrowserEngine::started());
        let app = AppCoordinator::new(
            store,
            engine,
            crate::coordinator::CoordinatorConfig {
                data_dir: Some(dir.path().to_path_buf()),
                scratch: true,
                ..Default::default()
            },
        );
        let profile = ProfileId::default_profile();
        let empty = futures::executor::block_on(app.search_full_text_history(
            profile.clone(),
            "encrypted".to_owned(),
            5,
        ))
        .unwrap();
        assert!(empty.is_none());

        let mut settings = Settings {
            history_full_text_enabled: true,
            ..Default::default()
        };
        app.sync_history_index_settings(&settings);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while app.history_index.lock().worker.is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let worker = app
            .history_index
            .lock()
            .worker
            .clone()
            .expect("worker started");
        let now = ardia_state::store::now_ms();
        assert!(worker.try_index(OwnedIndexDocument {
            profile: app.history_namespace(&profile),
            url: "https://docs.example.com/guide".to_owned(),
            title: "Guide".to_owned(),
            body: "Local encrypted history search works fast".to_owned(),
            visited_ms: now,
            retention_days: 30,
            now_ms: now,
        }));
        worker.flush();

        let hits = futures::executor::block_on(app.search_full_text_history(
            profile.clone(),
            "url:https://docs.example.com/guide encrypted".to_owned(),
            5,
        ))
        .unwrap()
        .expect("ready");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://docs.example.com/guide");

        settings.history_full_text_excluded_sites = vec!["example.com".to_owned()];
        app.sync_history_index_settings(&settings);
        worker.flush();
        let after_exclude = futures::executor::block_on(app.search_full_text_history(
            profile,
            "encrypted".to_owned(),
            5,
        ))
        .unwrap()
        .expect("ready");
        assert!(after_exclude.is_empty());

        drop(worker);
        settings.history_full_text_enabled = false;
        app.sync_history_index_settings(&settings);
        app.sync_history_index_settings(&settings);
        let db = db_path(dir.path());
        let wipe_deadline = std::time::Instant::now() + Duration::from_secs(5);
        while db.exists() && std::time::Instant::now() < wipe_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!db.exists());
    }
}
