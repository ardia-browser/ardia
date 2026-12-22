use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use ardia_state::tabs::Tab;
use ardia_state::{Action, BrowserState, NewTab, WindowId};
use ardia_theme::tokens::{icon_button, space};
use futures::future::LocalBoxFuture;
use gpui::{App, Context, ElementId, Entity, Hsla, SharedString, Window, div, prelude::*};
use serde::Deserialize;

use super::card::{initials, live_colors};
use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::primitives::controls::{Badge, BadgeTone, IconButton, separator};
use crate::primitives::favicon::{Favicon, render_favicon};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::ListRow;
use crate::primitives::shapes::Avatar;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::sidebar::hover_card;
use crate::window::chrome::Chrome;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    Calendar,
    Gmail,
    Github,
    Notion,
    Figma,
    HackerNews,
}

pub trait Provider {
    fn site(&self, state: &BrowserState, tab: &Tab) -> Option<Site>;
    fn document(&self, tab: &Tab) -> u64;
    fn read_preview(&self, tab: &Tab, force: bool) -> Option<Request>;
}

pub struct Request {
    pub cached: Option<Preview>,
    pub create: Option<String>,
    pub read: LocalBoxFuture<'static, Option<Preview>>,
}

#[derive(Clone, Deserialize)]
pub struct Preview {
    #[serde(skip)]
    pub document: (u64, u64),
    pub label: SharedString,
    pub rows: Vec<Row>,
    pub empty: SharedString,
    #[serde(default, rename = "cacheEmpty")]
    pub cache_empty: bool,
}

#[derive(Clone, Deserialize)]
pub struct Row {
    pub title: SharedString,
    pub detail: SharedString,
    pub url: String,
    #[serde(default)]
    pub mark: SharedString,
    #[serde(default)]
    pub badge: SharedString,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct HoverPreview {
    pub calendar: bool,
    pub site: bool,
}

impl HoverPreview {
    pub fn delay(self) -> Duration {
        Duration::from_millis(if self.site {
            200
        } else {
            ardia_theme::motion::HOVER_CARD_DELAY_MS
        })
    }
}

fn eligible(host: &dyn crate::UiHost, state: &BrowserState, tab: &Tab) -> Option<Site> {
    if tab.is_incognito() {
        return None;
    }
    let site = host.site_previews()?.site(state, tab)?;
    if host.shows_mini_player(&tab.id) {
        return None;
    }
    if site == Site::Calendar
        && super::views::calendar_tab(tab)
        && let Some(live) = host.live()
        && (!live.calendar.show_preview
            || host
                .calendar()
                .is_some_and(|view| view.access.connected() || !view.events.is_empty()))
    {
        return None;
    }
    Some(site)
}

pub(crate) fn supported(host: &dyn crate::UiHost, id: &ardia_state::TabId) -> bool {
    let state = host.store().snapshot();
    state.settings.show_site_previews
        && state
            .tab(id.as_str())
            .is_some_and(|tab| eligible(host, &state, tab).is_some())
}

pub(crate) fn loading_in_card(c: &Chrome, tab: &Tab) -> bool {
    c.state.settings.show_site_previews
        && hover_card::presents(c.window.id.as_str(), &tab.id)
        && eligible(c.host.as_ref(), c.state, tab).is_some()
}

#[derive(Clone, IntoElement)]
pub(crate) struct Slot {
    key: SharedString,
    host: Arc<dyn crate::UiHost>,
    tab: Arc<Tab>,
    document: (u64, u64),
    site: Site,
    favicon: Favicon,
    address: SharedString,
    p: Palette,
    emit: Emit,
    window: WindowId,
}

pub(crate) fn slot(c: &Chrome, tab: &Arc<Tab>, generation: u64) -> Option<Slot> {
    if !c.state.settings.show_site_previews
        || c.window.kind == ardia_state::windows::WindowKind::Incognito
    {
        return None;
    }
    let site = eligible(c.host.as_ref(), c.state, tab)?;
    let source = ardia_state::pin_share::holder_of(c.state, &tab.id).unwrap_or(tab);
    let document = (
        source.page.nav_seq,
        c.host.site_previews()?.document(source),
    );
    let mut key = DefaultHasher::new();
    (
        generation,
        &source.id,
        &tab.id,
        &tab.profile_id,
        &tab.container_id,
        &tab.url,
    )
        .hash(&mut key);
    Some(Slot {
        key: format!("site-preview:{}", key.finish()).into(),
        host: c.host.clone(),
        tab: tab.clone(),
        document,
        site,
        favicon: c.favicon(tab),
        address: hover_card::card_address(
            &tab.url,
            c.state.settings.show_full_url_in_tab_hover_menu,
        )
        .into(),
        p: *c.p,
        emit: c.emit.clone(),
        window: c.window.id.clone(),
    })
}

struct List {
    slot: Slot,
    create: Option<String>,
    data: Option<Preview>,
    task: Option<gpui::Task<()>>,
}

impl RenderOnce for Slot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let view: Entity<List> =
            window.use_keyed_state(ElementId::Name(self.key.clone()), cx, |window, cx| {
                let mut list = List {
                    slot: self.clone(),
                    create: None,
                    data: None,
                    task: None,
                };
                list.refresh(false, window, cx);
                list
            });
        view.update(cx, |list, cx| {
            let changed = list.slot.document != self.document;
            list.slot = self;
            if changed {
                list.data = None;
                list.refresh(false, window, cx);
                cx.notify();
            }
        });
        view
    }
}

impl List {
    fn refresh(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.task.is_some() {
            return;
        }
        let Some(request) = self
            .slot
            .host
            .site_previews()
            .and_then(|provider| provider.read_preview(&self.slot.tab, force))
        else {
            return;
        };
        self.create = request.create;
        if let Some(cached) = request.cached {
            self.data = Some(cached);
            return;
        }
        self.task = Some(cx.spawn_in(window, async move |view, cx| {
            let data = request.read.await;
            let _ = view.update_in(cx, |list, window, cx| {
                list.task = None;
                if let Some(preview) = &data {
                    list.slot.document = preview.document;
                }
                list.data = data;
                window.refresh();
                cx.notify();
            });
        }));
        if force {
            cx.notify();
        }
    }

    fn open(&self, url: &str) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let emit = self.slot.emit.clone();
        let id = self.slot.window.clone();
        let open = Msg::Store(Action::NewTab {
            window: id.clone(),
            tab: NewTab {
                url: Some(url.to_owned()),
                profile: Some(self.slot.tab.profile_id.clone()),
                container: self.slot.tab.container_id.clone(),
                ..NewTab::default()
            },
        });
        move |_, window, cx| {
            ardia_telemetry::counts::count("site_preview_opens");
            hover_card::dismiss(id.as_str(), window, cx);
            emit.send(open.clone(), window, cx);
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.slot.p;
        let title = match &self.data {
            Some(data) => data.label.clone(),
            None if self.task.is_some() => "Loading preview…".into(),
            None => self.slot.tab.display_title().into(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(space::M))
            .px(px(space::XS))
            .pb(px(space::M))
            .child(render_favicon(&self.slot.favicon, space::XXL, p))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        TextRole::Label
                            .apply(div())
                            .truncate()
                            .text_color(p.text)
                            .child(title),
                    )
                    .child(
                        TextRole::Caption
                            .apply(div())
                            .truncate()
                            .text_color(p.text_secondary)
                            .child(self.slot.address.clone()),
                    ),
            )
            .when_some(self.create.as_ref(), |d, url| {
                let (glyph, tip) = match self.slot.site {
                    Site::Gmail => (Icon::Pencil, "Compose email"),
                    Site::Calendar => (Icon::CalendarBadgePlus, "New event"),
                    Site::Notion => (Icon::Plus, "New page"),
                    _ => (Icon::Plus, "New file"),
                };
                d.child(
                    IconButton::new("preview-create", glyph, p)
                        .size(icon_button::S)
                        .label(tip)
                        .tooltip(tip, p)
                        .on_click(self.open(url)),
                )
            })
            .child(
                IconButton::new("preview-refresh", Icon::Reload, p)
                    .size(icon_button::S)
                    .label("Refresh preview")
                    .tooltip("Refresh preview", p)
                    .disabled(self.task.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.refresh(true, window, cx))),
            )
    }

    fn row(&self, index: usize, row: &Row) -> ListRow {
        let p = &self.slot.p;
        let site = self.slot.site;
        let (glyph, ink) = row.glyph(site, p);
        let mut item = ListRow::new(("site-item", index), p)
            .label(format!("{} {} {}", row.title, row.detail, row.badge))
            .padding(space::S, space::S)
            .interactive(!row.url.is_empty())
            .when(!row.url.is_empty(), |r| r.on_click(self.open(&row.url)));
        item = match site {
            Site::Gmail => item.child(Avatar::new(initials(&row.title), p).side(space::XXXL)),
            Site::Calendar => item.child(
                div()
                    .flex_none()
                    .w(px(space::XS))
                    .h(px(space::HUGE))
                    .rounded_full()
                    .bg(ink),
            ),
            Site::HackerNews => item.child(
                TextRole::Label
                    .apply(div())
                    .w(px(space::XL))
                    .text_center()
                    .text_color(p.text_secondary)
                    .child((index + 1).to_string()),
            ),
            _ => item.child(icon(glyph, space::XL, ink)),
        };
        item.child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    TextRole::BodyEmphasis
                        .apply(div())
                        .text_color(p.text)
                        .truncate()
                        .child(row.title.clone()),
                )
                .when(!row.detail.is_empty(), |d| {
                    d.child(
                        TextRole::Supporting
                            .apply(div())
                            .text_color(p.text_secondary)
                            .truncate()
                            .child(row.detail.clone()),
                    )
                }),
        )
        .when(!row.badge.is_empty(), |d| {
            if matches!(site, Site::Gmail | Site::Notion | Site::Figma) {
                d.child(
                    TextRole::Caption
                        .apply(div())
                        .text_color(p.text_secondary)
                        .child(row.badge.clone()),
                )
            } else {
                let tone = match (site, row.badge.as_str()) {
                    (Site::Calendar, "Now" | "Today") => BadgeTone::Accent,
                    (Site::Github, _) => BadgeTone::Custom {
                        fill: ink.opacity(ardia_theme::tokens::opacity::TINT_WASH),
                        ink: p.text,
                    },
                    _ => BadgeTone::Neutral,
                };
                d.child(Badge::new(row.badge.clone(), p).tone(tone))
            }
        })
    }
}

impl Row {
    fn glyph(&self, site: Site, p: &Palette) -> (Icon, Hsla) {
        let colors = live_colors(p);
        match site {
            Site::Github => match self.mark.as_str() {
                "passed" => (Icon::CheckCircle, colors.success),
                "failed" => (Icon::XMarkCircle, colors.failure),
                "pending" => (Icon::Clock, colors.pending),
                "review" => (Icon::PersonPair, p.icon),
                "branch" => (Icon::ArrowRight, p.icon),
                "checks" => (Icon::CheckCircle, p.icon),
                "issue" => (Icon::Circle, p.icon),
                "open" => (Icon::PullRequest, colors.success),
                "merged" => (Icon::PullRequest, colors.merged),
                "closed" => (Icon::PullRequest, colors.failure),
                _ => (Icon::PullRequest, p.text_secondary),
            },
            Site::Figma => (Icon::Grid, p.icon),
            Site::Calendar if self.badge == "Now" => (Icon::Calendar, colors.success),
            Site::Calendar if self.badge == "Today" => (Icon::Calendar, p.accent),
            _ => (Icon::DocText, p.text_secondary),
        }
    }
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.slot.p;
        let body = div()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(separator(p));
        let note = |text: SharedString| {
            TextRole::Supporting
                .apply(div())
                .text_color(p.text_secondary)
                .p(px(space::M))
                .child(text)
        };
        match &self.data {
            Some(data) if data.rows.is_empty() => body.child(note(data.empty.clone())),
            Some(data) => body.children(
                data.rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| self.row(i, row)),
            ),
            None if self.task.is_some() => body,
            None => body.child(note(
                "Couldn’t load the preview. Refresh to try again.".into(),
            )),
        }
    }
}
