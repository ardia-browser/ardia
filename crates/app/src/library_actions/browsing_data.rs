use engine::{BrowsingDataKind, Reply, Services};
use futures::channel::oneshot;
use state::ProfileId;
use state::actions::Action;
use state::closed::{Removed, forget_removed_pages};
use state::history::History;
use ui::ClearBrowsingData;

use crate::coordinator::AppCoordinator;
use crate::history_sync::RunningRangeClear;

pub(super) const HISTORY_KINDS: [BrowsingDataKind; 2] =
    [BrowsingDataKind::History, BrowsingDataKind::Downloads];
pub(super) const SITE_DATA_KINDS: [BrowsingDataKind; 2] =
    [BrowsingDataKind::SiteData, BrowsingDataKind::Cache];

async fn refused(what: &str, reply: Option<Reply<()>>) -> bool {
    let Some(reply) = reply else {
        return false;
    };
    let problem = reply.await.err();
    if let Some(problem) = &problem {
        log::warn!("{what} wasn't cleared: {problem}");
    }
    problem.is_some()
}

impl AppCoordinator {
    pub(crate) fn forget_history_in_engine(&self, profile: &ProfileId, urls: &[String]) {
        if urls.is_empty() || profile.is_incognito() {
            return;
        }
        let target = self.engine().zip(self.service_profile_dir(profile));
        let reply = target.map(|(engine, profile_dir)| {
            Services::new(engine.as_ref(), &profile_dir)
                .history()
                .delete_urls(urls)
        });
        let me = self.weak();
        self.spawn_under(crate::counted::token(), async move {
            if let Some(reply) = reply
                && let Err(problem) = reply.await
            {
                log::warn!("history pages weren't removed from the engine: {problem}");
            }
            if let Some(me) = me.upgrade() {
                me.post_effect_under(crate::counted::token(), |after_delete| {
                    drop(after_delete.clear_unlisted_icons());
                });
            }
        });
    }

    pub fn clear_container_data_for(
        &self,
        profile: ProfileId,
        container: state::ContainerId,
    ) -> oneshot::Receiver<bool> {
        let state = self.store().snapshot();
        let owned = state
            .profiles
            .get(&profile)
            .is_some_and(|owner| owner.container(&container).is_some());
        let (answer, reply) = oneshot::channel();
        if !owned {
            let _ = answer.send(false);
            return reply;
        }
        let cleared = self.container_work(
            crate::idle_profiles::ContainerWork::Clear,
            crate::reconcile::canonical_profile_folder(&state, &profile),
            self.engine_profile(&profile),
            container,
        );
        let me = self.weak();
        self.spawn(async move {
            let data_cleared = matches!(cleared.await, Ok(Ok(())));
            let icons_cleared = Self::unlisted_icons_cleared(me).await;
            let _ = answer.send(data_cleared && icons_cleared);
        });
        reply
    }

    pub(crate) fn forget_closed_pages(&self, profile: &ProfileId, removed: Removed<'_>) {
        let syncs = crate::sync_engine::ui_bridge::open_tabs_sync(self);
        self.store().edit(|state| {
            let mut next = state.clone();
            forget_removed_pages(&mut next, profile, removed, &syncs).then_some((next, ()))
        });
    }

    pub(crate) fn forget_closed_pages_deleted_by(&self, action: &Action) {
        match action {
            Action::RemoveHistory { profile, url } => {
                self.forget_closed_pages(profile, Removed::Pages(std::slice::from_ref(url)));
            }
            Action::RemoveHistoryPages { profile, urls } => {
                self.forget_closed_pages(profile, Removed::Pages(urls));
            }
            _ => {}
        }
    }

    fn forget_cleared_closed_pages(
        &self,
        engine: &str,
        request: &ClearBrowsingData,
        before: Option<&History>,
    ) {
        if request.history {
            let removed = Removed::Visited {
                since: request.since,
                until: request.started_at,
                before,
            };
            let syncs = crate::sync_engine::ui_bridge::open_tabs_sync(self);
            self.store().edit(|state| {
                let mut next = state.clone();
                state::closed::forget_engine_pages(&mut next, engine, removed, &syncs)
                    .then_some((next, ()))
            });
            self.store().flush_soon();
        }
    }

    fn forget_download_addresses(
        &self,
        profile: &ProfileId,
        engine_profile: &str,
        request: &ClearBrowsingData,
        until: Option<state::Millis>,
    ) {
        if request.history && !profile.is_incognito() {
            self.dispatch_quietly(Action::ClearDownloadAddresses {
                engine_profile: engine_profile.to_owned(),
                since: request.since,
                until,
            });
            self.store().flush_soon();
        }
    }

    pub(super) async fn engine_events_applied(me: &std::sync::Weak<Self>) {
        let (done, applied) = oneshot::channel();
        let Some(app) = me.upgrade() else {
            return;
        };
        app.post_effect_under(crate::counted::token(), move |_| {
            let _ = done.send(());
        });
        drop(app);
        let _ = applied.await;
    }

    pub(crate) fn clear_unused_data(
        &self,
        owner: ProfileId,
        request: ClearBrowsingData,
    ) -> oneshot::Receiver<bool> {
        let (answer, reply) = oneshot::channel();
        let (Some(note), Some(engine)) = (
            self.store().snapshot().unused_profile_data(owner.as_str()),
            self.engine(),
        ) else {
            let _ = answer.send(false);
            return reply;
        };
        let folder = crate::reconcile::chromium_profile_folder(&note.data);
        let me = self.weak();
        self.spawn(async move {
            let Ok(id) = engine.load_profile(&folder).await else {
                let _ = answer.send(false);
                return;
            };
            let Some(app) = me.upgrade() else { return };
            let valid = app
                .store()
                .snapshot()
                .unused_profile_data(owner.as_str())
                .as_ref()
                == Some(&note);
            let (done, cleared) = oneshot::channel();
            if valid {
                app.clear_loaded_data(owner, request, done, Some((note, id)));
            }
            drop(app);
            let ok = valid && cleared.await.unwrap_or(false);
            if let Some(app) = me.upgrade() {
                app.release_if_unreferenced_folder(&folder, id);
            }
            let _ = answer.send(ok);
        });
        reply
    }

    pub fn clear_browsing_data_for(
        &self,
        profile: ProfileId,
        request: ClearBrowsingData,
    ) -> oneshot::Receiver<bool> {
        let (answer, reply) = oneshot::channel();
        if !request.history && !request.site_data {
            let _ = answer.send(false);
            return reply;
        }
        if profile.is_incognito() || self.engine_profile(&profile).is_some() {
            self.clear_loaded_data(profile, request, answer, None);
        } else {
            let owner = self.store().snapshot().engine_profile(&profile);
            self.when_profile_loaded(
                &profile.clone(),
                Box::new(move |app| {
                    let state = app.store().snapshot();
                    if !state.profiles.contains_key(&profile)
                        || state.engine_profile(&profile) != owner
                    {
                        let _ = answer.send(false);
                        return;
                    }
                    app.clear_loaded_data(profile, request, answer, None);
                }),
            );
        }
        reply
    }

    fn clear_loaded_data(
        &self,
        profile: ProfileId,
        request: ClearBrowsingData,
        answer: oneshot::Sender<bool>,
        unused: Option<(
            state::profiles::ProfileDataToDelete,
            engine::EngineProfileId,
        )>,
    ) {
        let (carry_profile, id) = match &unused {
            Some((note, id)) => (note.data.clone(), Some(*id)),
            None => (
                self.store().snapshot().engine_profile(&profile),
                self.engine_profile(&profile),
            ),
        };
        let engine_side = self.engine().zip(id).filter(|_| !profile.is_incognito());
        if engine_side.is_none() && !profile.is_incognito() {
            let _ = answer.send(false);
            return;
        }
        let change = self.begin_clear_in(&carry_profile);
        let holds_carries = request.site_data || request.history;
        let carries_settled =
            holds_carries.then(|| crate::webkit::site_data::begin_site_data_clear(&carry_profile));
        let data_dir = self.config().data_dir.clone();
        struct BrowsingClearGuard {
            data_dir: Option<std::path::PathBuf>,
            profile: Option<String>,
            site_data: bool,
            history: bool,
        }
        impl BrowsingClearGuard {
            fn finish(&mut self, site_data: bool, history: bool) {
                if let Some(profile) = self.profile.take() {
                    crate::webkit::site_data::end_site_data_clear(
                        self.data_dir.as_deref(),
                        &profile,
                        site_data,
                        history,
                    );
                }
            }
        }
        impl Drop for BrowsingClearGuard {
            fn drop(&mut self) {
                self.finish(self.site_data, self.history);
            }
        }
        let mut clear_guard = holds_carries.then(|| BrowsingClearGuard {
            data_dir: data_dir.clone(),
            profile: Some(carry_profile.clone()),
            site_data: false,
            history: false,
        });
        let visits = self.store().snapshot().history.get(&carry_profile).cloned();
        let since = request.since.map(|ms| ms as f64);
        let me = self.weak();
        let consent = crate::counted::token();
        let webkit_profile = self.offers_webkit().then(|| carry_profile.clone());
        self.spawn_under(consent.clone(), async move {
            let _change = change;
            let carries_drained = match carries_settled {
                Some(settled) => settled.await,
                None => true,
            };
            if let Some((note, _)) = unused
                && me
                    .upgrade()
                    .and_then(|app| app.store().snapshot().unused_profile_data(profile.as_str()))
                    != Some(note)
            {
                let _ = answer.send(false);
                return;
            }
            if let Some(me) = me.upgrade() {
                me.forget_download_addresses(&profile, &carry_profile, &request, None);
            }
            let ask = |wanted: bool, kinds: &[BrowsingDataKind]| {
                let (engine, engine_profile) = engine_side.as_ref().filter(|_| wanted)?;
                Some(engine.clear_browsing_data(*engine_profile, kinds, since))
            };
            let range = request
                .since
                .filter(|_| request.history && engine_side.is_some());
            let range_clear = range.zip(me.upgrade()).map(|(since, me)| {
                RunningRangeClear::begin(&me, &carry_profile, (since, request.started_at))
            });
            let history_reply = ask(request.history, &HISTORY_KINDS);
            let site_data_reply = ask(request.site_data, &SITE_DATA_KINDS);
            let engine_asked = engine_side.is_some();
            drop(engine_side);
            let mut webkit_cleared = true;
            if let Some(webkit_profile) = webkit_profile {
                let (finished, cleared_webkit) = oneshot::channel();
                crate::webkit::page::clear_browsing_data(
                    &webkit_profile,
                    request.history,
                    request.site_data,
                    request.site_data,
                    request.since.map(|ms| ms as f64),
                    Box::new(move |ok| {
                        let _ = finished.send(ok);
                    }),
                );
                webkit_cleared = cleared_webkit.await.unwrap_or(false);
            }
            let held_back = !carries_drained || !webkit_cleared;
            if held_back {
                telemetry::counts::add_for(
                    consent.as_ref(),
                    if carries_drained {
                        "browsing_data_clear_webkit_failures"
                    } else {
                        "browsing_data_clear_carry_timeouts"
                    },
                    1,
                );
            }
            let history_refused = refused("history", history_reply).await;
            if let Some(range_clear) = range_clear {
                range_clear.answered(history_refused);
            }
            let site_data_refused = refused("site data", site_data_reply).await;
            if history_refused {
                Self::engine_events_applied(&me).await;
                if let Some(me) = me.upgrade() {
                    let kept = Action::KeepDownloadAddresses(carry_profile.clone(), request.since);
                    me.dispatch_quietly(kept);
                    me.store().flush_soon();
                }
            } else if let Some(me) = me.upgrade() {
                let ended = state::store::now_ms();
                me.forget_download_addresses(&profile, &carry_profile, &request, Some(ended));
            }
            if let Some(guard) = clear_guard.as_mut() {
                guard.finish(request.site_data, request.history);
            }
            if request.history
                && !history_refused
                && let Some(me) = me.upgrade()
            {
                me.forget_cleared_closed_pages(&carry_profile, &request, visits.as_deref());
                me.forget_visits_between(carry_profile, request.since, request.started_at);
                me.store().flush_soon();
            }
            let icons_cleared = match me.upgrade().map(|me| me.clear_stored_icons()) {
                Some(cleared) => cleared.await.unwrap_or(false),
                None => false,
            };
            let complete = !history_refused && !site_data_refused && !held_back && icons_cleared;
            if engine_asked {
                telemetry::counts::add_for(
                    consent.as_ref(),
                    if complete {
                        "browsing_data_clears"
                    } else {
                        "browsing_data_clear_failures"
                    },
                    1,
                );
            }
            let _ = answer.send(complete);
        });
    }
}
