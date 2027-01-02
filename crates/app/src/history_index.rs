use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use browsing::history_index::{
    FullTextHit, IndexRules, IndexStats, IndexStatus, parse_full_text_query,
};
use futures::channel::oneshot;
use state::history::History;
use state::settings::Settings;
use state::settled::Settled;
use state::{Action, BrowserState, ProfileId};
use storage::full_text::{IndexPolicy, Purge, SearchRequest};

use crate::coordinator::AppCoordinator;

mod follow;
mod host;
mod payload;
#[cfg(test)]
mod tests;
pub use host::HistoryIndexHost;
use host::{
    Access, Answer, DB_FILE_NAME, Job, Stage, Urgency, disk_lock, open_worker, settle_disk,
};

const ENGINE_KEEPS_HISTORY_MS: i64 = 90 * 24 * 60 * 60 * 1000;
const CLOCK_SLACK_MS: i64 = 60 * 1000;

pub use ui::host::IndexReply;

impl AppCoordinator {
    fn history_index_path(&self) -> Option<PathBuf> {
        Some(self.config.data_dir.as_ref()?.join(DB_FILE_NAME))
    }

    pub fn history_index_status(&self) -> IndexStatus {
        self.history_index.lock().status()
    }

    pub(crate) fn sync_history_index_settings(&self, settings: &Settings) {
        if self.apply_history_index_settings(settings) {
            self.follow_shown_history_pages();
        }
    }

    fn apply_history_index_settings(&self, settings: &Settings) -> bool {
        let (allow, block) = (
            &settings.history_full_text_allow_rules,
            &settings.history_full_text_block_rules,
        );
        let retention_days = settings.history_full_text_retention_days;
        let mut host = self.history_index.lock();
        if !settings.history_full_text_enabled {
            if !host.enabled() && host.epoch > 0 {
                let settled = host.settled();
                drop(host);
                if !settled {
                    self.tidy_history_index_disk(|_| {});
                }
                return false;
            }
            let abandoned = host.turn_off();
            drop(host);
            for (_, job) in abandoned {
                job(None);
            }
            self.history_index_changed();
            self.silence_history_pages();
            self.tidy_history_index_disk(|_| {});
            return false;
        }
        let rules_changed = !host.policy.rules.is_for(allow, block);
        if !rules_changed && host.policy.retention_days == retention_days && host.enabled() {
            return false;
        }
        let rules = if rules_changed {
            Arc::new(IndexRules::compile(allow, block))
        } else {
            Arc::clone(&host.policy.rules)
        };
        host.policy = IndexPolicy {
            retention_days,
            rules,
        };
        if let Stage::Ready(worker) = &host.stage {
            worker.set_policy(host.policy.clone());
        }
        let starts = !host.enabled();
        if starts {
            host.stage = Stage::Opening;
        }
        drop(host);
        self.history_index_changed();
        if starts {
            self.open_history_index();
        }
        true
    }

    fn tidy_history_index_disk(&self, done: impl FnOnce(bool) + Send + 'static) {
        let (Some(path), me) = (self.history_index_path(), self.weak()) else {
            done(true);
            return;
        };
        let disk = disk_lock(&self.history_index);
        let _ = crate::counted::utility_under(
            "ardia-history-index-wipe",
            crate::counted::token(),
            move || {
                let _held = disk.lock();
                if let Some(app) = me.upgrade() {
                    done(settle_disk(&app.history_index, &path));
                }
            },
        );
    }

    fn open_history_index(&self) {
        let epoch = self.history_index.lock().epoch;
        let (Some(path), Some(data_dir)) =
            (self.history_index_path(), self.config.data_dir.clone())
        else {
            self.finish_opening_history_index(epoch, Err(IndexStatus::Unavailable));
            return;
        };
        let scratch = self.config.scratch;
        let (me, disk) = (self.weak(), disk_lock(&self.history_index));
        let started = crate::counted::utility_under(
            "ardia-history-index-open",
            crate::counted::token(),
            move || {
                let _held = disk.lock();
                let Some(app) = me.upgrade() else {
                    return;
                };
                let policy = {
                    let host = app.history_index.lock();
                    if host.epoch != epoch {
                        return;
                    }
                    host.policy.clone()
                };
                let opened = if settle_disk(&app.history_index, &path) {
                    open_worker(path, &data_dir, scratch, policy, me.clone())
                } else {
                    Err(IndexStatus::Unavailable)
                };
                let unwanted = opened.as_ref().ok().cloned();
                if !app.finish_opening_history_index(epoch, opened)
                    && let Some(unwanted) = unwanted
                {
                    unwanted.stop();
                }
            },
        );
        if started.is_err() {
            self.finish_opening_history_index(epoch, Err(IndexStatus::Unavailable));
        }
    }

    fn finish_opening_history_index(
        &self,
        epoch: u64,
        opened: Result<Arc<storage::full_text::FullTextWorker>, IndexStatus>,
    ) -> bool {
        loop {
            let waiting = self.history_index.lock().finish_opening(epoch, &opened);
            let Some(waiting) = waiting else {
                return false;
            };
            let worker = opened.as_deref().ok();
            if waiting.is_empty() {
                break;
            }
            for (_, job) in waiting {
                job(worker);
            }
            if worker.is_none() {
                self.tidy_history_index_disk(|_| {});
                break;
            }
        }
        self.history_index_changed();
        true
    }

    pub(crate) fn page_text_saved_by(&self, deadline: Instant) -> Settled {
        let disk = disk_lock(&self.history_index);
        let Some(held) = disk.try_lock_until(deadline) else {
            return Settled::RUNNING;
        };
        let worker = match &self.history_index.lock().stage {
            Stage::Ready(worker) => Some(Arc::clone(worker)),
            _ => None,
        };
        if !worker.is_none_or(|worker| worker.flush_by(deadline)) {
            return Settled::RUNNING;
        }
        let owed = !self.history_index.lock().settled();
        let wiped = match self.history_index_path() {
            Some(path) if owed => settle_disk(&self.history_index, &path),
            _ => true,
        };
        drop(held);
        Settled::of(true, wiped)
    }

    pub(super) fn history_index_changed(&self) {
        self.history_index.lock().revision += 1;
        self.signal.emit(ui::host_data::HostTopics::PAGE_TEXT);
        self.wake();
    }

    pub(super) fn history_index_grew(&self) {
        self.history_index.lock().revision += 1;
        self.signal
            .emit(ui::host_data::HostTopics::PAGE_TEXT_STORED);
    }

    fn with_history_index(&self, urgency: Urgency, job: Job) {
        let access = self.history_index.lock().access(urgency, job);
        match access {
            Access::Now(worker, job) => job(Some(&worker)),
            Access::Refused(job) => job(None),
            Access::Queued { open: true } => self.open_history_index(),
            Access::Queued { open: false } => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn index_for_tests(
        &self,
        doc: storage::full_text::OwnedIndexDocument,
        stored: std::sync::mpsc::SyncSender<bool>,
    ) {
        self.with_history_index(
            Urgency::Routine,
            Box::new(move |worker| {
                let kept = worker.is_some_and(|worker| {
                    let kept = worker.try_index(doc);
                    worker.flush();
                    kept
                });
                let _ = stored.send(kept);
            }),
        );
    }

    pub(crate) fn purge_history_index(&self, purge: Purge) -> IndexReply<usize> {
        let (to, reply) = oneshot::channel();
        let answer = Answer {
            to,
            app: self.weak(),
        };
        let settings = self.store.snapshot().settings.clone();
        if settings.history_full_text_enabled && !self.history_index.lock().enabled() {
            self.apply_history_index_settings(&settings);
        }
        self.history_index.lock().deletions.note();
        let me = self.weak();
        self.with_history_index(
            Urgency::Deletion,
            Box::new(move |worker| match (worker, me.upgrade()) {
                (Some(worker), _) => worker.purge(purge, answer),
                (None, Some(app)) if !app.history_index.lock().settled() => {
                    app.tidy_history_index_disk(move |wiped| {
                        answer.send(wiped.then_some(0).ok_or(IndexStatus::Unavailable));
                    });
                }
                _ => answer.send(Ok(0)),
            }),
        );
        self.history_index_changed();
        reply
    }

    pub fn delete_history_index(&self, purge: Purge) -> IndexReply<usize> {
        if purge == Purge::Everything {
            return self.purge_history_index(purge);
        }
        let (to, reply) = oneshot::channel();
        let answer = Answer {
            to,
            app: self.weak(),
        };
        let me = self.weak();
        self.history_index.lock().deletions.note();
        self.with_history_index(
            Urgency::Asked,
            Box::new(move |worker| match worker {
                Some(worker) => worker.purge(purge, answer),
                None => answer.send(Err(unready(&me))),
            }),
        );
        self.history_index_changed();
        reply
    }

    pub(crate) fn page_text_deleted_by(&self, action: &Action) -> Vec<Purge> {
        let (Action::RemoveHistory { profile, .. }
        | Action::RemoveHistoryPages { profile, .. }
        | Action::ClearHistory { profile, .. }) = action
        else {
            return Vec::new();
        };
        let state = self.store.snapshot();
        if profile.is_incognito() || !state.settings.history_full_text_enabled {
            return Vec::new();
        }
        let of = |urls: Vec<String>| Purge::Urls {
            profile: state.engine_profile(profile),
            urls,
            since_ms: i64::MIN,
        };
        match action {
            Action::RemoveHistory { url, .. } => vec![of(vec![url.clone()])],
            Action::RemoveHistoryPages { urls, .. } => vec![of(urls.clone())],
            Action::ClearHistory { since, until, .. } => {
                let affected = match (since, state.history_of(profile)) {
                    (Some(_), Some(history)) => pages_visited_between(history, *since, *until),
                    _ => Vec::new(),
                };
                let range = Purge::Range {
                    profile: Some(state.engine_profile(profile)),
                    since_ms: *since,
                    until_ms: *until,
                };
                let mut purges = vec![range];
                if !affected.is_empty() {
                    purges.push(of(affected));
                }
                purges
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn purge_deleted_history_index(
        &self,
        before: &BrowserState,
        profile: String,
        all: bool,
        ranges: &[(i64, i64)],
        urls: &[&str],
    ) {
        if !before.settings.history_full_text_enabled {
            return;
        }
        if all {
            drop(self.purge_history_index(Purge::Profile(profile)));
            return;
        }
        for (since, until) in ranges {
            drop(self.purge_history_index(Purge::Range {
                profile: Some(profile.clone()),
                since_ms: Some(*since),
                until_ms: *until,
            }));
        }
        let expired = state::store::now_ms() - ENGINE_KEEPS_HISTORY_MS + CLOCK_SLACK_MS;
        let history = before.history.get(&profile).map(Arc::as_ref);
        let (gone, unsure) = deleted_pages(history, ranges, urls, expired);
        for (urls, since_ms) in [(gone, i64::MIN), (unsure, expired)] {
            if !urls.is_empty() {
                drop(self.purge_history_index(Purge::Urls {
                    profile: profile.clone(),
                    urls,
                    since_ms,
                }));
            }
        }
    }

    pub(crate) async fn purge_history_index_range(
        &self,
        profile: &ProfileId,
        since_ms: Option<i64>,
        until_ms: i64,
        affected_urls: Vec<String>,
    ) -> bool {
        if profile.is_incognito() {
            return true;
        }
        let profile = self.store.snapshot().engine_profile(profile);
        let range = self.purge_history_index(Purge::Range {
            profile: Some(profile.clone()),
            since_ms,
            until_ms,
        });
        let urls = self.purge_history_index(Purge::Urls {
            profile,
            urls: affected_urls,
            since_ms: i64::MIN,
        });
        let (range, urls) = futures::future::join(range, urls).await;
        [range, urls]
            .into_iter()
            .all(|done| done.is_ok_and(|purged| purged.is_ok()))
    }

    pub(crate) fn purge_deleted_profile_text(&self, deleted: Option<&ProfileId>, data: &str) {
        let state = self.store.snapshot();
        let shared = state
            .profiles
            .keys()
            .any(|id| Some(id) != deleted && state.engine_profile(id) == data);
        if !shared && !deleted.is_some_and(ProfileId::is_incognito) {
            drop(self.purge_history_index(Purge::Profile(data.to_owned())));
        }
    }

    pub fn history_index_revision(&self) -> u64 {
        self.history_index.lock().revision
    }

    pub fn history_index_stats(&self) -> IndexReply<IndexStats> {
        self.history_index_stats_with(Urgency::Routine)
    }

    pub fn retry_history_index(&self) -> IndexReply<IndexStats> {
        self.history_index_stats_with(Urgency::Asked)
    }

    fn history_index_stats_with(&self, urgency: Urgency) -> IndexReply<IndexStats> {
        let (to, reply) = oneshot::channel();
        let answer = Answer {
            to,
            app: self.weak(),
        };
        let me = self.weak();
        self.with_history_index(
            urgency,
            Box::new(move |worker| match worker {
                Some(worker) => worker.stats(answer),
                None => answer.send(Err(unready(&me))),
            }),
        );
        reply
    }

    pub fn search_full_text_history(
        &self,
        profile: &ProfileId,
        query: &str,
        limit: usize,
    ) -> IndexReply<Vec<FullTextHit>> {
        let (to, reply) = oneshot::channel();
        let answer = Answer {
            to,
            app: self.weak(),
        };
        if profile.is_incognito() {
            answer.send(Ok(Vec::new()));
            return reply;
        }
        let request = SearchRequest {
            profile: self.store.snapshot().engine_profile(profile),
            query: parse_full_text_query(query),
            limit,
        };
        let me = self.weak();
        self.with_history_index(
            Urgency::Routine,
            Box::new(move |worker| match worker {
                Some(worker) => worker.search(request, answer),
                None => answer.send(Err(unready(&me))),
            }),
        );
        reply
    }
}

#[must_use]
pub fn pages_visited_between(
    history: &History,
    since_ms: Option<i64>,
    until_ms: i64,
) -> Vec<String> {
    history
        .entries()
        .filter(|entry| {
            since_ms.is_none_or(|since| {
                entry
                    .visit_times
                    .iter()
                    .any(|visit| (since..=until_ms).contains(visit))
            })
        })
        .map(|entry| entry.url.clone())
        .collect()
}

fn deleted_pages(
    history: Option<&History>,
    ranges: &[(i64, i64)],
    urls: &[&str],
    expired: i64,
) -> (Vec<String>, Vec<String>) {
    let known = |url: &str| {
        let entry = history.and_then(|history| history.get(url));
        entry.is_some_and(|entry| entry.last_visit >= expired)
    };
    let (mut gone, unsure): (Vec<String>, Vec<String>) = urls
        .iter()
        .map(|url| (*url).to_owned())
        .partition(|url| known(url));
    if let Some(history) = history {
        for (since, until) in ranges {
            gone.extend(pages_visited_between(history, Some(*since), *until));
        }
    }
    (gone, unsure)
}

fn unready(app: &std::sync::Weak<AppCoordinator>) -> IndexStatus {
    match app.upgrade().map(|app| app.history_index_status()) {
        Some(IndexStatus::Ready | IndexStatus::Opening) | None => IndexStatus::Unavailable,
        Some(status) => status,
    }
}
