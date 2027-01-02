use std::sync::Arc;

use futures::{FutureExt as _, StreamExt as _};
use gpui::{Context, Window};
use state::omnibox::SuggestRequest;
use state::omnibox::engines::SearchEngine;
use state::omnibox::providers::{PluginProvider, ProviderRow};
use state::{BrowserState, ProfileId, WindowId};

use crate::host::UiHost;
use crate::host_data::{HostSubscription, HostTopics};
use crate::omnibox::hero::{HOOK_PROVIDER_PREFIX, PROVIDER_DEADLINE_MS};
use crate::omnibox::{
    ActiveProvider, CommandPanel, ProviderAnswer, ProviderQuery, SearchScope, active_providers,
};

pub const REMOTE_DEBOUNCE_MS: u64 = 120;
pub const PAGE_TEXT_PROVIDER: &str = "builtin:pageText";
const PAGE_TEXT_ROWS: usize = 3;
const PAGE_TEXT_SHORTEST: usize = 3;

pub fn scoped_engine(
    state: &BrowserState,
    profile: &ProfileId,
    scope: Option<&SearchScope>,
) -> Option<SearchEngine> {
    let id = scope?.engine_id.as_ref()?;

    state
        .search_engines(profile)
        .into_iter()
        .find(|e| &e.id == id)
}

pub fn discover_providers(
    host: &dyn UiHost,
    state: &BrowserState,
    window: &WindowId,
) -> Vec<ActiveProvider> {
    let private = crate::pages::links::private_window(state, window);
    let mut plugins: Vec<PluginProvider> = if private {
        Vec::new()
    } else {
        host.hook_omnibox_providers()
    };
    if !private && state.settings.history_full_text_enabled {
        plugins.push(PluginProvider {
            id: PAGE_TEXT_PROVIDER.to_owned(),
            title: crate::i18n::t("On the page").to_owned(),
            keyword: None,
            global: true,
        });
    }
    active_providers(state, window, &plugins, &|key| {
        key == PAGE_TEXT_PROVIDER || host.automation_approved(key)
    })
}

fn page_text_row(hit: state::history_index::FullTextHit) -> ProviderRow {
    let snippet: String = hit.snippet.iter().map(|part| part.text.as_str()).collect();
    ProviderRow {
        title: if hit.title.is_empty() {
            hit.url.clone()
        } else {
            hit.title
        },
        url: hit.url,
        subtitle: (!snippet.is_empty()).then_some(snippet),
        icon: None,
    }
}

fn page_text_rows(
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    query: &str,
) -> futures::future::LocalBoxFuture<'static, Option<Vec<ProviderRow>>> {
    host.search_page_text(profile, query, PAGE_TEXT_ROWS)
        .map(|found| {
            let hits = found.ok().and_then(Result::ok).unwrap_or_default();
            Some(hits.into_iter().map(page_text_row).collect())
        })
        .boxed_local()
}

type PageTextChanges = (
    HostSubscription,
    futures::channel::mpsc::UnboundedReceiver<()>,
);

fn page_text_changes(host: &dyn UiHost) -> Option<PageTextChanges> {
    let (changed, changes) = futures::channel::mpsc::unbounded();
    let subscription = host
        .host_signal()?
        .subscribe(HostTopics::PAGE_TEXT, move |_| {
            let _ = changed.unbounded_send(());
        });
    Some((subscription, changes))
}

pub fn window_profile(state: &BrowserState, window: &WindowId) -> ProfileId {
    state
        .window(window.as_str())
        .map(|w| w.profile_id.clone())
        .unwrap_or_else(|| state.last_active_profile())
}

pub fn window_search_engine(state: &BrowserState, window: &WindowId) -> SearchEngine {
    state.default_search_engine(&window_profile(state, window))
}

pub struct RemoteAsk {
    pub profile: ProfileId,
    pub request: SuggestRequest,
    pub key: String,
    pub round: u64,
}

impl CommandPanel {
    pub(crate) fn begin_remote(
        &mut self,
        state: &BrowserState,
        window: &WindowId,
    ) -> Option<RemoteAsk> {
        self.cancel_remote();
        let (profile, request, key) = self.remote_request(state, window)?;
        Some(RemoteAsk {
            profile,
            request,
            key,
            round: self.remote_round,
        })
    }

    pub(super) fn cancel_remote(&mut self) {
        self.remote_round = self.remote_round.wrapping_add(1);
        self.remote_task = None;
    }
}

pub fn query_engine<V: 'static>(
    host: &Arc<dyn UiHost>,
    state: &BrowserState,
    window_id: &WindowId,
    panel: &mut CommandPanel,
    window: &mut Window,
    cx: &mut Context<V>,
    deliver: impl FnOnce(&mut V, &RemoteAsk, Option<&str>, &mut Context<V>) + 'static,
) {
    let Some(ask) = panel.begin_remote(state, window_id) else {
        return;
    };
    let host = Arc::clone(host);
    let task = cx.spawn_in(window, async move |view, cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(REMOTE_DEBOUNCE_MS))
            .await;
        let body = host
            .search_suggestions(ask.profile.clone(), ask.request.clone())
            .await
            .ok()
            .flatten();
        let _ = view.update(cx, |view, cx| deliver(view, &ask, body.as_deref(), cx));
    });
    panel.remote_task = Some(task);
}

pub fn query_providers<V: 'static>(
    host: &Arc<dyn UiHost>,
    profile: ProfileId,
    panel: &mut CommandPanel,
    window: &mut Window,
    cx: &mut Context<V>,
    deliver: impl Fn(&mut V, ProviderAnswer, &mut Window, &mut Context<V>) + Clone + 'static,
) {
    let round = panel.begin_provider_round();
    for (id, query, ask) in panel.provider_requests() {
        let rows: futures::future::LocalBoxFuture<'static, Option<Vec<ProviderRow>>> = match ask {
            ProviderQuery::Plugin if id == PAGE_TEXT_PROVIDER => {
                if query.trim().chars().count() < PAGE_TEXT_SHORTEST {
                    continue;
                }
                page_text_rows(host, &profile, &query)
            }
            ProviderQuery::Plugin if id.starts_with(HOOK_PROVIDER_PREFIX) => host
                .query_hook_omnibox_provider(&id, &query)
                .map(Result::ok)
                .boxed_local(),
            ProviderQuery::Plugin => continue,
            ProviderQuery::Remote { request, template } => {
                let host = Arc::clone(host);
                let profile = profile.clone();
                let executor = cx.background_executor().clone();
                async move {
                    executor
                        .timer(std::time::Duration::from_millis(REMOTE_DEBOUNCE_MS))
                        .await;
                    let Some(body) = host
                        .search_suggestions(profile, request)
                        .await
                        .ok()
                        .flatten()
                    else {
                        return Some(Vec::new());
                    };
                    let parsed = executor
                        .spawn(async move {
                            serde_json::from_str::<serde_json::Value>(&body)
                                .ok()
                                .map(|value| {
                                    state::omnibox::providers::parse_provider_reply(
                                        &value,
                                        template.as_deref(),
                                    )
                                })
                                .unwrap_or_default()
                        })
                        .await;
                    Some(parsed)
                }
                .boxed_local()
            }
        };
        let deliver = deliver.clone();
        let mut changes = (id == PAGE_TEXT_PROVIDER)
            .then(|| page_text_changes(host.as_ref()))
            .flatten();
        let (host, profile) = (Arc::clone(host), profile.clone());
        let task = cx.spawn_in(window, async move |view, cx| {
            let mut rows = rows;
            loop {
                let deadline = std::time::Duration::from_millis(PROVIDER_DEADLINE_MS);
                let timer = cx.background_executor().timer(deadline);
                let answer = futures::future::select(rows, Box::pin(timer)).await;
                if let futures::future::Either::Left((Some(rows), _)) = answer {
                    let (id, query) = (id.clone(), query.clone());
                    let _ = view.update_in(cx, |view, window, cx| {
                        deliver(
                            view,
                            ProviderAnswer {
                                id,
                                query,
                                rows,
                                round,
                            },
                            window,
                            cx,
                        );
                    });
                }
                let Some((_subscription, changed)) = &mut changes else {
                    return;
                };
                if changed.next().await.is_none() {
                    return;
                }
                rows = page_text_rows(&host, &profile, &query);
            }
        });
        panel.keep_provider_task(task);
    }
}
