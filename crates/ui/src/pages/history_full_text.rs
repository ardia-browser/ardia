use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Modifiers,
    MouseDownEvent, SharedString, Styled, Task, Window, div, prelude::*,
};
use state::history::History;
use state::history_index::{FullTextHit, HitKind, QueryScope, SnippetPart, parse_full_text_query};
use state::{BrowserState, ProfileId};

use super::history::{Ctx, HistoryUi, enter_rows, show_row_menu};
use super::history_model::host_label;
use super::links::{OpenMode, open_mode_for};
use super::shell::PAGE_WIDTH;
use crate::host::UiHost;
use crate::i18n::{t, tf};
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::favicon::{render_favicon, resolve_history_favicon};
use crate::primitives::focus_reveal;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::{Row, group, group_header};
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;

pub const MOST_HITS: usize = 50;
pub const FIRST_HITS: usize = 4;
const SHORTEST_QUERY: usize = 2;
const SHOWN_HOST: f32 = 220.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    query: String,
    profile: ProfileId,
    history: usize,
    allow: Vec<String>,
    block: Vec<String>,
    days: u32,
    revision: u64,
}

impl Asked {
    fn still_fits(&self, other: &Self) -> bool {
        self.profile == other.profile && self.allow == other.allow && self.block == other.block
    }
}

#[derive(Default)]
pub struct PageTextHits {
    asked: Option<Asked>,
    pub hits: Vec<FullTextHit>,
    pub expanded: bool,
    pub focus_search: bool,
    rows: Vec<FocusHandle>,
    task: Option<Task<()>>,
}

impl PageTextHits {
    pub fn shown(&self) -> &[FullTextHit] {
        let most = if self.expanded { MOST_HITS } else { FIRST_HITS };
        self.hits.get(..most).unwrap_or(&self.hits)
    }

    pub fn last_row(&self) -> Option<&FocusHandle> {
        self.rows.get(self.shown().len().checked_sub(1)?)
    }

    fn keep(&mut self, hits: Vec<FullTextHit>, cx: &mut Context<HistoryUi>) {
        let mut old: Vec<Option<(String, FocusHandle)>> = self
            .hits
            .drain(..)
            .zip(self.rows.drain(..))
            .map(|(hit, row)| Some((hit.url, row)))
            .collect();
        let mut rows: Vec<Option<FocusHandle>> = hits
            .iter()
            .map(|hit| {
                let same = old
                    .iter_mut()
                    .find(|row| row.as_ref().is_some_and(|(url, _)| *url == hit.url))?;
                same.take().map(|(_, row)| row)
            })
            .collect();
        for (row, left) in rows.iter_mut().zip(old) {
            if row.is_none() {
                *row = left.map(|(_, row)| row);
            }
        }
        self.rows = rows
            .into_iter()
            .map(|row| row.unwrap_or_else(|| cx.focus_handle().tab_stop(true)))
            .collect();
        self.hits = hits;
    }
}

fn wanted(
    state: &BrowserState,
    profile: &ProfileId,
    history: Option<&Arc<History>>,
    query: &str,
    revision: u64,
) -> Option<Asked> {
    let settings = &state.settings;
    let query = query.trim();
    let parsed = parse_full_text_query(query);
    let long_enough = query.chars().count() >= SHORTEST_QUERY
        && (!parsed.terms.is_empty() || parsed.scope != QueryScope::Global);
    (settings.history_full_text_enabled && !profile.is_incognito() && long_enough).then(|| Asked {
        query: query.to_owned(),
        profile: profile.clone(),
        history: history.map_or(0, |history| Arc::as_ptr(history) as usize),
        allow: settings.history_full_text_allow_rules.clone(),
        block: settings.history_full_text_block_rules.clone(),
        days: settings.history_full_text_retention_days,
        revision,
    })
}

pub fn follow_query(
    ui: &Entity<HistoryUi>,
    host: &Arc<dyn UiHost>,
    state: &BrowserState,
    profile: &ProfileId,
    history: Option<&Arc<History>>,
    query: &str,
    cx: &mut App,
) {
    let wanted = wanted(state, profile, history, query, host.page_text_revision());
    if ui.read(cx).page_text.asked == wanted {
        return;
    }
    ui.update(cx, |ui, cx| {
        let text = &mut ui.page_text;
        let fits = matches!((&text.asked, &wanted), (Some(old), Some(new)) if old.still_fits(new));
        if !fits {
            text.hits.clear();
            text.rows.clear();
        }
        if text.asked.as_ref().map(|asked| &asked.query) != wanted.as_ref().map(|new| &new.query) {
            text.expanded = false;
        }
        text.task = wanted.as_ref().map(|asked| {
            let reply = host.search_page_text(profile, &asked.query, MOST_HITS);
            let asked = asked.clone();
            cx.spawn(async move |this, cx| {
                let hits = reply.await.ok().and_then(Result::ok).unwrap_or_default();
                let _ = this.update(cx, |ui: &mut HistoryUi, cx: &mut Context<HistoryUi>| {
                    if ui.page_text.asked.as_ref() == Some(&asked) {
                        ui.page_text.keep(hits, cx);
                        cx.notify();
                    }
                });
            })
        });
        text.asked = wanted;
    });
}

pub fn scope_label(query: &str) -> Option<String> {
    match parse_full_text_query(query).scope {
        QueryScope::Global => None,
        QueryScope::Site(site) => Some(tf("Searching text on {site}", &[("site", &site)])),
        QueryScope::Url(url) => Some(tf("Searching text in {url}", &[("url", &url)])),
    }
}

pub fn without_scope(query: &str) -> String {
    let scoped = |piece: &str| {
        ["site:", "url:"].iter().any(|name| {
            piece
                .get(..name.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(name))
        })
    };
    query
        .split_whitespace()
        .filter(|piece| !scoped(piece))
        .collect::<Vec<_>>()
        .join(" ")
}

fn centered(child: impl IntoElement) -> gpui::Div {
    div().w_full().flex().justify_center().child(
        div()
            .w(px(PAGE_WIDTH))
            .max_w_full()
            .px(px(space::XL))
            .child(child),
    )
}

pub fn scope_banner(
    query: &str,
    p: &Palette,
    on_clear: impl Fn(&mut App) + 'static,
) -> Option<AnyElement> {
    let label = scope_label(query)?;
    let banner = div()
        .debug_selector(|| "history-scope".into())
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
            div().debug_selector(|| "history-clear-scope".into()).child(
                PushButton::new("history-clear-scope", "Clear filter", p)
                    .kind(ButtonKind::Link)
                    .on_click(move |_, _, cx| on_clear(cx)),
            ),
        );
    Some(centered(banner).into_any_element())
}

pub fn snippet_line(parts: &[SnippetPart], p: &Palette) -> AnyElement {
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .text_size(px(type_size::small()))
        .children(parts.iter().enumerate().map(|(at, part)| {
            let last = at + 1 == parts.len();
            let text = div()
                .whitespace_nowrap()
                .child(SharedString::from(part.text.clone()));
            let text = if last {
                text.min_w_0().flex_shrink(1.).truncate()
            } else {
                text.flex_none()
            };
            if part.matched {
                text.font_weight(FontWeight::SEMIBOLD).text_color(p.text)
            } else {
                text.text_color(p.text_secondary)
            }
        }))
        .into_any_element()
}

pub fn origin_label(hit: &FullTextHit) -> String {
    let host = host_label(&hit.url);
    match (&hit.kind, hit.source_url.as_deref().map(host_label)) {
        (HitKind::Link | HitKind::Post, Some(source)) if source != host => tf(
            "{host} · seen on {source}",
            &[("host", &host), ("source", &source)],
        ),
        _ => host,
    }
}

type OpenHit = Box<dyn Fn(&str, Modifiers)>;
type HitMenu = Box<dyn Fn(&FullTextHit, &MouseDownEvent, &mut App)>;
type LeaveHits = Box<dyn Fn(&mut Window, &mut App)>;

pub struct HitActions {
    pub open: OpenHit,
    pub background: Box<dyn Fn(&str)>,
    pub menu: HitMenu,
    pub leave: LeaveHits,
}

fn hit_key(
    at: usize,
    rows: &[FocusHandle],
    actions: &HitActions,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let next = match event.keystroke.key.as_str() {
        "down" => rows.get(at + 1),
        "up" => at.checked_sub(1).and_then(|at| rows.get(at)),
        "backspace" | "delete" => {
            cx.stop_propagation();
            return;
        }
        _ => return,
    };
    cx.stop_propagation();
    match next {
        Some(row) => focus_reveal::go_to(row, window, cx),
        None if event.keystroke.key == "down" => (actions.leave)(window, cx),
        None => {}
    }
}

fn hits_group(
    ui: &Entity<HistoryUi>,
    host: &Arc<dyn UiHost>,
    profile: &ProfileId,
    text: &PageTextHits,
    actions: HitActions,
    p: &Palette,
) -> Option<AnyElement> {
    if text.hits.is_empty() {
        return None;
    }
    let actions = std::rc::Rc::new(actions);
    let focuses: std::rc::Rc<[FocusHandle]> =
        text.rows.iter().take(text.shown().len()).cloned().collect();
    let rows = text.shown().iter().enumerate().map(|(at, hit)| {
        let title = if hit.title.is_empty() {
            hit.url.clone()
        } else {
            hit.title.clone()
        };
        let label = origin_label(hit);
        let favicon = resolve_history_favicon(
            &hit.url,
            None,
            &host_label(&hit.url),
            host.as_ref(),
            profile,
        );
        let (open, url) = (std::rc::Rc::clone(&actions), hit.url.clone());
        let (middle, middle_url) = (std::rc::Rc::clone(&actions), hit.url.clone());
        let (menu, chosen) = (std::rc::Rc::clone(&actions), hit.clone());
        let heading = div()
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
                    .child(SharedString::from(title.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(px(SHOWN_HOST))
                    .truncate()
                    .text_size(px(type_size::small()))
                    .text_color(p.text_tertiary)
                    .child(SharedString::from(label)),
            );
        let (keys, rows) = (std::rc::Rc::clone(&actions), std::rc::Rc::clone(&focuses));
        div()
            .debug_selector(move || format!("history-text-hit-{at}"))
            .on_key_down(move |event, window, cx| {
                hit_key(at, &rows, &keys, event, window, cx);
            })
            .on_mouse_down(gpui::MouseButton::Middle, move |_, _, cx| {
                cx.stop_propagation();
                (middle.background)(&middle_url);
            })
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                (menu.menu)(&chosen, event, cx);
            })
            .child(
                Row::new(
                    SharedString::from(format!("history-text-hit:{}", hit.url)),
                    p,
                )
                .icon(render_favicon(&favicon, 16., p))
                .title_element(heading)
                .label(title)
                .keyboard(focuses[at].clone())
                .description_element(snippet_line(&hit.snippet, p))
                .on_click(move |event, _, _| (open.open)(&url, event.modifiers())),
            )
            .into_any_element()
    });
    let hidden = text.hits.len() - text.shown().len();
    let ui = ui.clone();
    let more = (hidden > 0).then(|| {
        div()
            .debug_selector(|| "history-text-more".into())
            .pt(px(space::S))
            .child(
                PushButton::new(
                    "history-text-more",
                    tf("Show {count} more", &[("count", &hidden.to_string())]),
                    p,
                )
                .kind(ButtonKind::Link)
                .on_click(move |_, _, cx| {
                    ui.update(cx, |ui, cx| {
                        ui.page_text.expanded = true;
                        cx.notify();
                    });
                }),
            )
    });
    Some(
        centered(
            div()
                .debug_selector(|| "history-text-hits".into())
                .child(group_header(p, t("On the page"), None))
                .child(group(p, rows))
                .children(more),
        )
        .into_any_element(),
    )
}

pub(super) fn page_text_hits(ctx: &Ctx, state: &HistoryUi) -> Option<AnyElement> {
    let (open, menu, leave, background) = (ctx.clone(), ctx.clone(), ctx.clone(), ctx.clone());
    hits_group(
        &ctx.ui,
        &ctx.host,
        &ctx.profile,
        &state.page_text,
        HitActions {
            background: Box::new(move |url| background.open(url, OpenMode::Background)),
            leave: Box::new(move |window, cx| {
                enter_rows(&leave, window, cx);
            }),
            open: Box::new(move |url, modifiers| {
                let mode = open_mode_for(
                    crate::keybindings::primary_held(&modifiers),
                    modifiers.shift,
                    modifiers.alt,
                    false,
                );
                open.open(url, mode);
            }),
            menu: Box::new(move |hit, event, cx| {
                let links = menu.ui.read(cx).menu_targets(&hit.url, &hit.title);
                let stored = hit.kind != state::history_index::HitKind::Link;
                show_row_menu(
                    &menu,
                    links,
                    stored,
                    event.position,
                    event.modifiers.alt,
                    cx,
                );
            }),
        },
        &ctx.p,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: HitKind, url: &str, source: Option<&str>) -> FullTextHit {
        FullTextHit {
            kind,
            url: url.to_owned(),
            source_url: source.map(str::to_owned),
            ..FullTextHit::default()
        }
    }

    #[test]
    fn scopes_are_named_and_removed() {
        assert_eq!(scope_label("rust async"), None);
        assert_eq!(
            scope_label("site:docs.rs async").as_deref(),
            Some("Searching text on docs.rs")
        );
        assert_eq!(
            scope_label("url:https://docs.rs/tokio runtime").as_deref(),
            Some("Searching text in https://docs.rs/tokio")
        );
        assert_eq!(
            without_scope("Site:docs.rs async url:https://a.b await"),
            "async await"
        );
    }

    #[test]
    fn a_result_says_where_it_was_seen_only_when_that_is_elsewhere() {
        for (found, label) in [
            (hit(HitKind::Page, "https://a.example/1", None), "a.example"),
            (
                hit(
                    HitKind::Post,
                    "https://x.com/j/status/1",
                    Some("https://x.com/home"),
                ),
                "x.com",
            ),
            (
                hit(
                    HitKind::Link,
                    "https://news.example/a",
                    Some("https://blog.example/"),
                ),
                "news.example · seen on blog.example",
            ),
        ] {
            assert_eq!(origin_label(&found), label);
        }
    }

    #[test]
    fn a_few_results_show_first_and_the_rest_on_request() {
        let mut text = PageTextHits {
            hits: vec![FullTextHit::default(); 9],
            ..PageTextHits::default()
        };
        assert_eq!(text.shown().len(), FIRST_HITS);
        text.expanded = true;
        assert_eq!(text.shown().len(), 9);
        text.hits.truncate(2);
        assert_eq!(text.shown().len(), 2);
    }

    #[test]
    fn nothing_is_asked_when_off_private_or_too_short() {
        let mut state = BrowserState::from_session(
            state::persistence::session::SessionData::fresh(Default::default()),
            1,
        );
        let profile = ProfileId::default_profile();
        assert!(wanted(&state, &profile, None, "quantum", 0).is_none());
        Arc::make_mut(&mut state.settings).history_full_text_enabled = true;
        assert!(wanted(&state, &profile, None, "quantum", 0).is_some());
        assert!(wanted(&state, &profile, None, "q", 0).is_none());
        assert!(wanted(&state, &profile, None, "\"\"", 0).is_none());
        let private = ProfileId::incognito(&state::WindowId::new("w"), &profile);
        assert!(wanted(&state, &private, None, "quantum", 0).is_none());
    }
}
