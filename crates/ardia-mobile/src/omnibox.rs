use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_omnibox::bangs::Bangs;
use ardia_omnibox::engines::{
    CustomSearchEngine, SearchEngine, all_engines, engine_by_id, parse_remote_suggestions,
};
use ardia_omnibox::safety::{LONGEST_QUERY, clamp_text};
use ardia_omnibox::suggest::{
    OpenTabRow, PageRow, SuggestOptions as InnerOptions, Suggestion as InnerSuggestion,
    SuggestionIndex, build_suggestions,
};
use ardia_omnibox::url::{InputKind as InnerKind, classify, resolve_input};
use ardia_omnibox::{Millis, TabId};
use parking_lot::RwLock;

use crate::cancel::CancelToken;
use crate::core::Inner;
use crate::error::{CoreError, CoreResult, InvalidReason};

const LONGEST_REMOTE_BODY: usize = 256 * 1024;
const LONGEST_BANGS_DOCUMENT: usize = 8 * 1024 * 1024;
const INDEXED_HISTORY: u32 = 5000;
const INDEXED_BOOKMARKS: u32 = 5000;
const MOST_SUGGESTIONS: u32 = 20;
const MOST_REMOTE: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CustomEngine {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchConfig {
    pub engine_id: String,
    pub custom_engines: Vec<CustomEngine>,
    pub website_first: bool,
    pub switch_to_open_tab: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EngineInfo {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub host: String,
    pub custom: bool,
    pub brand_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum InputKind {
    Url { url: String },
    Search { query: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteSite {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteSuggestions {
    pub queries: Vec<String>,
    pub sites: Vec<RemoteSite>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SuggestOptions {
    pub limit: u32,
    pub now_ms: i64,
    pub current_tab_id: Option<String>,
    pub current_url: Option<String>,
    pub prevent_inline: bool,
    pub remote: RemoteSuggestions,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Suggestion {
    Page {
        key: String,
        url: String,
        title: String,
        favicon: Option<String>,
        tab_id: Option<String>,
        bookmarked: bool,
        visited: bool,
    },
    Search {
        key: String,
        query: String,
        url: String,
        engine: String,
        suggested: bool,
        bang: bool,
    },
    Calc {
        key: String,
        expression: String,
        value: String,
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SuggestResult {
    pub items: Vec<Suggestion>,
    pub completion: String,
}

fn suggestion(item: InnerSuggestion) -> Option<Suggestion> {
    let key = item.key();
    Some(match item {
        InnerSuggestion::Page {
            url,
            title,
            favicon,
            tab_id,
            bookmarked,
            visited,
        } => Suggestion::Page {
            key,
            url,
            title,
            favicon,
            tab_id: tab_id.map(|id| id.as_str().to_owned()),
            bookmarked,
            visited,
        },
        InnerSuggestion::Search {
            query,
            url,
            engine,
            suggested,
            bang,
        } => Suggestion::Search {
            key,
            query,
            url,
            engine,
            suggested,
            bang,
        },
        InnerSuggestion::Calc {
            expression,
            value,
            url,
        } => Suggestion::Calc {
            key,
            expression,
            value,
            url,
        },
        InnerSuggestion::Action { .. }
        | InnerSuggestion::Extension { .. }
        | InnerSuggestion::Provider { .. } => return None,
    })
}

struct Config {
    engines: Vec<SearchEngine>,
    engine: SearchEngine,
    custom: Vec<CustomSearchEngine>,
    website_first: bool,
    switch_to_open_tab: bool,
}

pub(crate) struct OmniboxState {
    config: RwLock<Config>,
    bangs: RwLock<Option<Arc<Bangs>>>,
    index: RwLock<Option<Arc<SuggestionIndex>>>,
    stale: AtomicBool,
}

impl OmniboxState {
    pub(crate) fn new() -> Self {
        let engines = all_engines(&[], &[], "");
        let engine = engine_by_id(&engines, "google");
        Self {
            config: RwLock::new(Config {
                engines,
                engine,
                custom: Vec::new(),
                website_first: true,
                switch_to_open_tab: true,
            }),
            bangs: RwLock::new(None),
            index: RwLock::new(None),
            stale: AtomicBool::new(true),
        }
    }

    pub(crate) fn mark_stale(&self) {
        self.stale.store(true, Ordering::Release);
    }

    fn bangs(&self) -> Arc<Bangs> {
        if let Some(bangs) = self.bangs.read().as_ref() {
            return Arc::clone(bangs);
        }
        let custom = self.config.read().custom.clone();
        let built = Arc::new(Bangs::bundled().with_custom(&custom));
        *self.bangs.write() = Some(Arc::clone(&built));
        built
    }
}

#[derive(uniffi::Object)]
pub struct Omnibox {
    pub(crate) inner: Arc<Inner>,
}

fn engine_info(engine: &SearchEngine) -> EngineInfo {
    EngineInfo {
        id: engine.id.clone(),
        name: engine.name.clone(),
        keyword: engine.keyword.clone(),
        host: engine.host(),
        custom: engine.custom,
        brand_color: engine.brand_color.clone(),
    }
}

fn build_index(inner: &Inner) -> CoreResult<Arc<SuggestionIndex>> {
    let state = &inner.omnibox;
    if !state.stale.swap(false, Ordering::AcqRel)
        && let Some(index) = state.index.read().as_ref()
    {
        return Ok(Arc::clone(index));
    }
    let history = inner.store.history_summary(INDEXED_HISTORY)?;
    let marks = inner.store.bookmark_urls(INDEXED_BOOKMARKS)?;
    let index = Arc::new(SuggestionIndex::build(
        history.iter().map(|row| PageRow {
            url: &row.url,
            title: &row.title,
            favicon: None,
            visits: row.visits,
            last_visit: row.last_visit_ms,
        }),
        marks.iter().map(|(url, title)| PageRow {
            url,
            title,
            favicon: None,
            visits: 0,
            last_visit: 0,
        }),
    ));
    *state.index.write() = Some(Arc::clone(&index));
    Ok(index)
}

#[uniffi::export]
impl Omnibox {
    pub fn configure(&self, config: SearchConfig) -> CoreResult<()> {
        let custom: Vec<CustomSearchEngine> = config
            .custom_engines
            .into_iter()
            .map(|engine| CustomSearchEngine {
                id: engine.id,
                name: engine.name,
                keyword: engine.keyword,
                url: engine.url,
                brand_color: None,
            })
            .collect();
        let engines = all_engines(&custom, &[], "");
        if !engines.iter().any(|engine| engine.id == config.engine_id) {
            return Err(CoreError::invalid("engine", InvalidReason::NotAllowed));
        }
        let engine = engine_by_id(&engines, &config.engine_id);
        *self.inner.omnibox.config.write() = Config {
            engines,
            engine,
            custom,
            website_first: config.website_first,
            switch_to_open_tab: config.switch_to_open_tab,
        };
        *self.inner.omnibox.bangs.write() = None;
        Ok(())
    }

    #[must_use]
    pub fn engines(&self) -> Vec<EngineInfo> {
        self.inner
            .omnibox
            .config
            .read()
            .engines
            .iter()
            .map(engine_info)
            .collect()
    }

    #[must_use]
    pub fn current_engine(&self) -> EngineInfo {
        engine_info(&self.inner.omnibox.config.read().engine)
    }

    #[must_use]
    pub fn classify(&self, text: String) -> InputKind {
        match classify(&clamp_text(&text, LONGEST_QUERY)) {
            InnerKind::Url(url) => InputKind::Url { url },
            InnerKind::Search(query) => InputKind::Search { query },
        }
    }

    #[must_use]
    pub fn resolve(&self, text: String) -> String {
        let template = self.inner.omnibox.config.read().engine.url.clone();
        resolve_input(&clamp_text(&text, LONGEST_QUERY), &template)
    }

    #[must_use]
    pub fn remote_request(&self, query: String) -> Option<String> {
        self.inner
            .omnibox
            .config
            .read()
            .engine
            .suggest_request(&query)
    }

    #[must_use]
    pub fn parse_remote(&self, body: Vec<u8>) -> RemoteSuggestions {
        if body.len() > LONGEST_REMOTE_BODY {
            return RemoteSuggestions {
                queries: Vec::new(),
                sites: Vec::new(),
            };
        }
        let text = String::from_utf8_lossy(&body);
        let parsed = parse_remote_suggestions(&text);
        RemoteSuggestions {
            queries: parsed
                .queries
                .into_iter()
                .take(MOST_REMOTE)
                .map(|query| clamp_text(&query, LONGEST_QUERY))
                .collect(),
            sites: parsed
                .sites
                .into_iter()
                .filter(|(url, _)| ardia_omnibox::safety::is_clean_url(url))
                .take(MOST_REMOTE)
                .map(|(url, title)| RemoteSite {
                    url,
                    title: ardia_omnibox::safety::clean_title(&title),
                })
                .collect(),
        }
    }

    pub fn load_bangs(&self, document: Vec<u8>) -> CoreResult<Option<String>> {
        if document.len() > LONGEST_BANGS_DOCUMENT {
            return Err(CoreError::TooLarge {
                field: "bangs".to_owned(),
                limit: u64::try_from(LONGEST_BANGS_DOCUMENT).unwrap_or(u64::MAX),
            });
        }
        let text = std::str::from_utf8(&document)
            .map_err(|_| CoreError::invalid("bangs", InvalidReason::Malformed))?;
        let (etag, bangs) = Bangs::from_document(text)
            .ok_or_else(|| CoreError::invalid("bangs", InvalidReason::Malformed))?;
        let custom = self.inner.omnibox.config.read().custom.clone();
        *self.inner.omnibox.bangs.write() = Some(Arc::new(bangs.with_custom(&custom)));
        Ok(etag)
    }

    pub async fn suggest(
        &self,
        query: String,
        options: SuggestOptions,
        cancel: Option<Arc<CancelToken>>,
    ) -> CoreResult<SuggestResult> {
        let inner = Arc::clone(&self.inner);
        self.inner
            .worker
            .run_cancellable(cancel, move |token| {
                suggest_now(&inner, &query, &options, token)
            })
            .await
    }
}

fn suggest_now(
    inner: &Inner,
    query: &str,
    options: &SuggestOptions,
    token: &CancelToken,
) -> CoreResult<SuggestResult> {
    let query = clamp_text(query, LONGEST_QUERY);
    let index = build_index(inner)?;
    if token.is_cancelled() {
        return Err(CoreError::Cancelled);
    }
    let snapshot = inner.store.snapshot();
    let ids: Vec<TabId> = snapshot
        .open
        .iter()
        .chain(snapshot.privates.iter())
        .map(|tab| TabId::new(&tab.id))
        .collect();
    let tabs: Vec<OpenTabRow<'_>> = snapshot
        .open
        .iter()
        .chain(snapshot.privates.iter())
        .zip(ids.iter())
        .map(|(tab, id)| OpenTabRow {
            id,
            url: &tab.url,
            title: &tab.title,
            custom_title: None,
            favicon: tab.favicon_url.as_deref(),
        })
        .collect();
    let bangs = inner.omnibox.bangs();
    let config = inner.omnibox.config.read();
    let current_tab = options.current_tab_id.as_deref().map(TabId::new);
    let remote_sites: Vec<(String, String)> = options
        .remote
        .sites
        .iter()
        .take(MOST_REMOTE)
        .map(|site| (site.url.clone(), site.title.clone()))
        .collect();
    let remote: Vec<String> = options
        .remote
        .queries
        .iter()
        .take(MOST_REMOTE)
        .cloned()
        .collect();
    let mut inner_options = InnerOptions::new(&config.engine, Millis::from(options.now_ms));
    inner_options.limit = usize::try_from(options.limit.clamp(1, MOST_SUGGESTIONS)).unwrap_or(8);
    inner_options.website_first = config.website_first;
    inner_options.switch_to_open_tab = config.switch_to_open_tab;
    inner_options.prevent_inline = options.prevent_inline;
    inner_options.current_tab = current_tab.as_ref();
    inner_options.current_url = options.current_url.as_deref();
    inner_options.remote = &remote;
    inner_options.remote_sites = &remote_sites;
    inner_options.bangs = Some(&bangs);
    let result = build_suggestions(&query, &index, &tabs, &inner_options);
    Ok(SuggestResult {
        items: result.items.into_iter().filter_map(suggestion).collect(),
        completion: result.completion,
    })
}
