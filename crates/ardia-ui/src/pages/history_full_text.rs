use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::history::HistoryEntry;
use ardia_state::history_index::{
    FullTextHit, QueryScope, SnippetPart, canonical_url, parse_full_text_query,
};
use gpui::{AnyElement, App, Entity, FontWeight, SharedString, Styled, Task, div, prelude::*};

use crate::host::{NativeMenuItem, UiHost};
use crate::look::Palette;
use crate::pages::history::HistoryUi;
use crate::pages::history_model::{HistoryLayout, layout_history, shown_rows};
use crate::pages::shell::PAGE_WIDTH;
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearRange {
    Hour,
    Day,
    Week,
    Month,
    All,
}

impl ClearRange {
    pub const ALL: [ClearRange; 5] = [
        ClearRange::Hour,
        ClearRange::Day,
        ClearRange::Week,
        ClearRange::Month,
        ClearRange::All,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ClearRange::Hour => "Last hour",
            ClearRange::Day => "Last 24 hours",
            ClearRange::Week => "Last 7 days",
            ClearRange::Month => "Last 4 weeks",
            ClearRange::All => "All time",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ClearRange::Hour => "hour",
            ClearRange::Day => "day",
            ClearRange::Week => "week",
            ClearRange::Month => "month",
            ClearRange::All => "all",
        }
    }

    pub fn span_ms(self) -> Option<i64> {
        match self {
            ClearRange::Hour => Some(3_600_000),
            ClearRange::Day => Some(86_400_000),
            ClearRange::Week => Some(7 * 86_400_000),
            ClearRange::Month => Some(28 * 86_400_000),
            ClearRange::All => None,
        }
    }
}

pub const SNIPPET_ROW_HEIGHT: f32 = 56.0;
pub const SEARCH_DEBOUNCE_MS: u64 = 80;
pub const FULL_TEXT_SEARCH_LIMIT: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FullTextConfig {
    pub enabled: bool,
    pub retention_days: u32,
    pub excluded_sites: Vec<String>,
}

#[derive(Default)]
pub struct HistoryFullText {
    pub query: String,
    pub retention_days: u32,
    pub excluded_sites: Vec<String>,
    pub round: u64,
    pub hits: Vec<FullTextHit>,
    pub snippets: HashMap<String, Vec<SnippetPart>>,
    pub task: Option<Task<()>>,
}

impl HistoryFullText {
    pub fn clear(&mut self) {
        self.round = self.round.wrapping_add(1);
        self.query.clear();
        self.hits.clear();
        self.snippets.clear();
        self.task = None;
    }

    pub fn apply_hits(&mut self, hits: Vec<FullTextHit>) {
        self.snippets.clear();
        for hit in &hits {
            if !hit.snippet.is_empty() {
                self.snippets
                    .insert(canonical_url(&hit.url).to_owned(), hit.snippet.clone());
            }
        }
        self.hits = hits;
    }

    #[cfg(test)]
    fn snippet_for(&self, url: &str) -> Option<&[SnippetPart]> {
        lookup_snippet(&self.snippets, url)
    }
}

pub fn lookup_snippet<'a>(
    snippets: &'a HashMap<String, Vec<SnippetPart>>,
    url: &str,
) -> Option<&'a [SnippetPart]> {
    snippets.get(canonical_url(url)).map(Vec::as_slice)
}

pub fn merge_full_text_layout(
    base: &HistoryLayout,
    query: &str,
    hits: &[FullTextHit],
    now: i64,
) -> Rc<HistoryLayout> {
    let parsed = parse_full_text_query(query);
    let scoped = !matches!(parsed.scope, QueryScope::Global);
    if hits.is_empty() {
        if scoped {
            return Rc::new(layout_history(&[], "", now));
        }
        return Rc::new(base.clone());
    }
    let mut by_url: HashMap<String, HistoryEntry> = HashMap::new();
    if !scoped {
        for row in &base.rows {
            by_url.insert(
                canonical_url(&row.url).to_owned(),
                HistoryEntry {
                    url: row.url.clone(),
                    title: row.title.clone(),
                    favicon: row.favicon.clone(),
                    visits: 1,
                    last_visit: row.last_visit,
                    visit_times: vec![row.last_visit],
                },
            );
        }
    }
    for hit in hits {
        by_url
            .entry(canonical_url(&hit.url).to_owned())
            .or_insert_with(|| HistoryEntry {
                url: hit.url.clone(),
                title: hit.title.clone(),
                favicon: None,
                visits: 1,
                last_visit: hit.visited_ms,
                visit_times: vec![hit.visited_ms],
            });
    }
    let mut entries: Vec<HistoryEntry> = by_url.into_values().collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_visit));
    let refs: Vec<&HistoryEntry> = entries.iter().collect();
    Rc::new(layout_history(&refs, "", now))
}

pub fn scope_label(query: &str) -> Option<String> {
    match parse_full_text_query(query).scope {
        QueryScope::Global => None,
        QueryScope::Site(site) => Some(crate::i18n::tf(
            "Searching text on {site}",
            &[("site", &site)],
        )),
        QueryScope::Url(url) => Some(crate::i18n::tf("Searching text in {url}", &[("url", &url)])),
    }
}

pub fn strip_scope(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|part| {
            !(part.starts_with("site:")
                || part.starts_with("SITE:")
                || part.starts_with("url:")
                || part.starts_with("URL:"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn scope_banner(
    query: &str,
    p: &Palette,
    on_clear: impl Fn(&mut gpui::App) + 'static,
) -> Option<AnyElement> {
    let label = scope_label(query)?;
    Some(
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(PAGE_WIDTH))
                    .max_w_full()
                    .px(px(space::XL))
                    .pt(px(space::S))
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(icon(Icon::Search, 12., p.text_secondary))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(type_size::small()))
                            .text_color(p.text_secondary)
                            .child(SharedString::from(label)),
                    )
                    .child(
                        PushButton::new("history-clear-scope", "Clear filter", p)
                            .kind(ButtonKind::Link)
                            .on_click(move |_, _, cx| on_clear(cx)),
                    ),
            )
            .into_any_element(),
    )
}

pub fn snippet_line(parts: &[SnippetPart], p: &Palette) -> AnyElement {
    let last_idx = parts.len().saturating_sub(1);
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .text_size(px(type_size::small()))
        .children(parts.iter().enumerate().map(|(idx, part)| {
            let base = if idx == last_idx && !part.matched {
                div().min_w_0().flex_shrink(1.).truncate()
            } else {
                div().flex_none()
            };
            if part.matched {
                base.font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(SharedString::from(part.text.clone()))
            } else {
                base.text_color(p.text_secondary)
                    .child(SharedString::from(part.text.clone()))
            }
        }))
        .into_any_element()
}

pub fn row_title_block(
    title: String,
    label: String,
    host_max_width: f32,
    snippet: Option<&[SnippetPart]>,
    p: &Palette,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::ML))
                .child(
                    div()
                        .min_w_0()
                        .flex_shrink(1.)
                        .truncate()
                        .text_size(px(type_size::body()))
                        .text_color(p.text)
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .flex_none()
                        .max_w(px(host_max_width))
                        .truncate()
                        .text_size(px(type_size::small()))
                        .text_color(p.text_tertiary)
                        .child(SharedString::from(label)),
                ),
        )
        .when_some(snippet, |this, parts| this.child(snippet_line(parts, p)))
        .into_any_element()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowMenuItem {
    OpenInNewTab,
    OpenInSplitView,
    OpenInNewWindow,
    OpenInIncognitoWindow,
    OpenAllInNewTabs,
    OpenAllInNewWindow,
    OpenAllInIncognitoWindow,
    CopyLink,
    CopyLinkAsMarkdown,
    MoreFromThisSite,
    SearchTextInPage,
    Remove,
}

pub fn history_row_menu(count: usize, alternate: bool) -> Vec<Vec<(RowMenuItem, String)>> {
    let copy = if alternate {
        (
            RowMenuItem::CopyLinkAsMarkdown,
            if count == 1 {
                "Copy Link as Markdown".to_owned()
            } else {
                format!("Copy {count} Links as Markdown")
            },
        )
    } else {
        (
            RowMenuItem::CopyLink,
            if count == 1 {
                "Copy Link".to_owned()
            } else {
                format!("Copy {count} Links")
            },
        )
    };
    if count > 1 {
        return vec![
            vec![
                (
                    RowMenuItem::OpenAllInNewTabs,
                    format!("Open {count} in New Tabs"),
                ),
                (
                    RowMenuItem::OpenAllInNewWindow,
                    format!("Open {count} in New Window"),
                ),
                (
                    RowMenuItem::OpenAllInIncognitoWindow,
                    format!("Open {count} in Incognito Window"),
                ),
            ],
            vec![copy],
            vec![(
                RowMenuItem::Remove,
                format!("Remove {count} Pages from History…"),
            )],
        ];
    }
    vec![
        vec![
            (RowMenuItem::OpenInNewTab, "Open in New Tab".to_owned()),
            (
                RowMenuItem::OpenInSplitView,
                "Open in Split View".to_owned(),
            ),
            (RowMenuItem::OpenInNewWindow, "New Window".to_owned()),
            (
                RowMenuItem::OpenInIncognitoWindow,
                "Incognito Window".to_owned(),
            ),
        ],
        vec![
            copy,
            (
                RowMenuItem::MoreFromThisSite,
                "More from This Site".to_owned(),
            ),
            (
                RowMenuItem::SearchTextInPage,
                "Search Text in This Page".to_owned(),
            ),
        ],
        vec![(RowMenuItem::Remove, "Remove from History".to_owned())],
    ]
}

pub fn native_row_menu(count: usize) -> Vec<NativeMenuItem> {
    if count > 1 {
        return vec![
            NativeMenuItem::new("openAll", format!("Open {count} in New Tabs"), "plus.app"),
            NativeMenuItem::new(
                "openAllWindow",
                format!("Open {count} in New Window"),
                "macwindow.badge.plus",
            ),
            NativeMenuItem::new(
                "openAllIncognito",
                format!("Open {count} in Incognito Window"),
                "eyeglasses",
            ),
            NativeMenuItem::separator(),
            NativeMenuItem::new("copy", format!("Copy {count} Links"), "link"),
            NativeMenuItem::new(
                "copyMarkdown",
                format!("Copy {count} Links as Markdown"),
                "link",
            )
            .alternate(),
            NativeMenuItem::separator(),
            NativeMenuItem::new(
                "remove",
                format!("Remove {count} Pages from History…"),
                "trash",
            ),
        ];
    }
    vec![
        NativeMenuItem::new("tab", "Open in New Tab", "plus.app"),
        NativeMenuItem::new("split", "Open in Split View", "rectangle.split.2x1"),
        NativeMenuItem::new("openIn", "Open in", "macwindow").children(vec![
            NativeMenuItem::new("window", "New Window", "macwindow.badge.plus"),
            NativeMenuItem::new("incognito", "Incognito Window", "eyeglasses"),
        ]),
        NativeMenuItem::separator(),
        NativeMenuItem::new("copy", "Copy Link", "link"),
        NativeMenuItem::new("copyMarkdown", "Copy Link as Markdown", "link").alternate(),
        NativeMenuItem::new("more", "More from This Site", "magnifyingglass"),
        NativeMenuItem::new(
            "searchInPage",
            "Search Text in This Page",
            "magnifyingglass",
        ),
        NativeMenuItem::separator(),
        NativeMenuItem::new("remove", "Remove from History", "trash"),
    ]
}

pub fn sync_full_text_search(
    ui: &Entity<HistoryUi>,
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    query: &str,
    config: &FullTextConfig,
    cx: &mut App,
) {
    if !config.enabled {
        let had_state = {
            let state = ui.read(cx);
            !state.full_text.query.is_empty()
                || !state.full_text.hits.is_empty()
                || !state.full_text.snippets.is_empty()
        };
        if had_state {
            let now = ardia_state::store::now_ms();
            ui.update(cx, |ui, _| {
                ui.full_text.clear();
                let base = ui.index.layout(query, now);
                ui.layout = Rc::new(base);
                let next = shown_rows(&ui.layout.rows, &ui.selection);
                ui.set_selection(next);
                ui.items_revision = ui.items_revision.wrapping_add(1);
            });
        }
        return;
    }
    let settings_changed = {
        let state = ui.read(cx);
        state.full_text.retention_days != config.retention_days
            || state.full_text.excluded_sites != config.excluded_sites
    };
    if settings_changed {
        let now = ardia_state::store::now_ms();
        ui.update(cx, |ui, _| {
            let had_hits = !ui.full_text.hits.is_empty() || !ui.full_text.snippets.is_empty();
            ui.full_text.clear();
            ui.full_text.retention_days = config.retention_days;
            ui.full_text.excluded_sites = config.excluded_sites.clone();
            if had_hits {
                let base = ui.index.layout(query, now);
                ui.layout = Rc::new(base);
                let next = shown_rows(&ui.layout.rows, &ui.selection);
                ui.set_selection(next);
                ui.items_revision = ui.items_revision.wrapping_add(1);
            }
        });
    }
    if query.trim().is_empty() {
        if !ui.read(cx).full_text.query.is_empty() {
            ui.update(cx, |ui, _| ui.full_text.clear());
        }
        return;
    }
    if ui.read(cx).full_text.query == query {
        return;
    }
    let host = Arc::clone(host);
    let profile = profile.clone();
    let search_query = query.to_owned();
    ui.update(cx, |ui, cx| {
        ui.full_text.round = ui.full_text.round.wrapping_add(1);
        let round = ui.full_text.round;
        ui.full_text.hits.clear();
        ui.full_text.snippets.clear();
        ui.full_text.query = search_query.clone();
        ui.full_text.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(SEARCH_DEBOUNCE_MS))
                .await;
            let hits = host
                .search_full_text_history(profile, search_query.clone(), FULL_TEXT_SEARCH_LIMIT)
                .await
                .ok()
                .flatten();
            let now = ardia_state::store::now_ms();
            let _ = this.update(cx, |ui, cx| {
                if ui.full_text.round != round {
                    return;
                }
                let Some(hits) = hits else {
                    ui.full_text.query.clear();
                    return;
                };
                ui.full_text.apply_hits(hits);
                let base = ui.index.layout(&search_query, now);
                ui.layout = merge_full_text_layout(&base, &search_query, &ui.full_text.hits, now);
                let next = shown_rows(&ui.layout.rows, &ui.selection);
                ui.set_selection(next);
                ui.items_revision = ui.items_revision.wrapping_add(1);
                cx.notify();
            });
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hit(url: &str, title: &str, visited_ms: i64) -> FullTextHit {
        FullTextHit {
            url: url.to_owned(),
            title: title.to_owned(),
            visited_ms,
            snippet: vec![
                SnippetPart {
                    text: "hello ".to_owned(),
                    matched: false,
                },
                SnippetPart {
                    text: "world".to_owned(),
                    matched: true,
                },
            ],
        }
    }

    #[test]
    fn scope_label_and_strip_scope_handle_site_and_url() {
        assert_eq!(scope_label("rust async"), None);
        assert_eq!(
            scope_label("site:docs.rs async"),
            Some("Searching text on docs.rs".to_owned())
        );
        assert_eq!(
            scope_label("url:https://docs.rs/tokio runtime"),
            Some("Searching text in https://docs.rs/tokio".to_owned())
        );
        assert_eq!(strip_scope("site:docs.rs async await"), "async await");
        assert_eq!(strip_scope("url:https://docs.rs/tokio runtime"), "runtime");
    }

    #[test]
    fn merge_full_text_layout_unions_global_and_scopes_filtered_queries() {
        let now = 1_700_000_000_000;
        let existing = HistoryEntry {
            url: "https://example.com/a".to_owned(),
            title: "Alpha".to_owned(),
            favicon: None,
            visits: 1,
            last_visit: now - 1_000,
            visit_times: vec![now - 1_000],
        };
        let base = layout_history(&[&existing], "", now);
        let hits = vec![sample_hit("https://docs.rs/tokio", "Tokio", now - 500)];

        let global = merge_full_text_layout(&base, "world", &hits, now);
        assert_eq!(global.rows.len(), 2);

        let scoped = merge_full_text_layout(&base, "site:docs.rs world", &hits, now);
        assert_eq!(scoped.rows.len(), 1);
        assert_eq!(scoped.rows[0].url, "https://docs.rs/tokio");

        let scoped_empty = merge_full_text_layout(&base, "site:docs.rs missing", &[], now);
        assert!(scoped_empty.rows.is_empty());
    }

    #[test]
    fn history_full_text_apply_and_clear_updates_snippets() {
        let mut state = HistoryFullText::default();
        let hit = sample_hit("https://docs.rs/tokio", "Tokio", 10);
        state.query = "world".to_owned();
        state.apply_hits(vec![hit]);
        assert!(state.snippet_for("https://docs.rs/tokio").is_some());

        state.clear();
        assert!(state.query.is_empty());
        assert!(state.hits.is_empty());
        assert!(state.snippet_for("https://docs.rs/tokio").is_none());
    }
}
