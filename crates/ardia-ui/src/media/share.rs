use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ardia_state::TabId;
use ardia_theme::layout::panel;
use ardia_theme::tokens::{TypeSize, radius, space};
use gpui::{
    AnyElement, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img,
    prelude::*,
};

use crate::host::UiHost;
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::popovers::panel::{header, pill, primary_pill, surface};
use crate::primitives::controls::{ButtonKind, PushButton, Segmented};
use crate::primitives::presence::Presence;
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;

mod keys;

pub use keys::picker_key;

pub const WIDTH: f32 = 600.0;
pub const THUMB_WIDTH: f64 = 320.0;
pub const ASPECT: f32 = 10.0 / 16.0;
pub const LIST_MAX_HEIGHT: f32 = 360.0;
pub const SHARE_BAR_HEIGHT: f32 = 38.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceKind {
    Window,
    Screen,
}

impl SourceKind {
    pub const ALL: [SourceKind; 2] = [SourceKind::Window, SourceKind::Screen];

    pub fn title(self) -> &'static str {
        match self {
            SourceKind::Window => "Windows",
            SourceKind::Screen => "Entire Screen",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySource {
    pub id: String,
    pub kind: SourceKind,
    pub name: String,
    pub app: String,
    pub pid: Option<i32>,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayRequest {
    pub id: String,
    pub origin: String,
    pub frame_origin: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabShare {
    pub id: u64,
    pub captured: TabId,
    pub origin: String,
    pub dismissed: HashSet<TabId>,
}

#[derive(Clone, Debug)]
struct PickerState {
    request: String,
    segment: SourceKind,
    picked: HashMap<SourceKind, String>,
    order: Vec<String>,
    columns: usize,
}

impl PickerState {
    fn fresh(request: &str) -> PickerState {
        PickerState {
            request: request.to_owned(),
            segment: SourceKind::Window,
            picked: HashMap::new(),
            order: Vec::new(),
            columns: 3,
        }
    }
}

thread_local! {
    static PICKERS: RefCell<HashMap<TabId, PickerState>> = RefCell::new(HashMap::new());
}

fn with_picker<R>(tab: &TabId, request: &str, f: impl FnOnce(&mut PickerState) -> R) -> R {
    PICKERS.with(|pickers| {
        let mut pickers = pickers.borrow_mut();
        let state = pickers
            .entry(tab.clone())
            .or_insert_with(|| PickerState::fresh(request));
        if state.request != request {
            *state = PickerState::fresh(request);
        }
        f(state)
    })
}

pub fn columns_for(width: f32) -> usize {
    if width < 560.0 { 2 } else { 3 }
}

pub fn card_width(width: f32, columns: usize) -> f32 {
    ((width - 2.0 * panel::ROW_INSET - (columns as f32 - 1.0) * space::M) / columns as f32).floor()
}

fn display_host(origin: &str) -> String {
    let host = ardia_state::omnibox::url::host_of(origin);
    if host.is_empty() {
        origin.to_owned()
    } else {
        host
    }
}

pub fn receiver(request: &DisplayRequest) -> String {
    let frame = display_host(&request.frame_origin);
    let page = display_host(&request.origin);
    if !frame.is_empty() && frame != page {
        format!("{frame}, a frame on this page,")
    } else {
        page
    }
}

pub fn subtitle(request: &DisplayRequest) -> String {
    format!("{} will see what you choose.", receiver(request))
}

struct Card {
    id: String,
    title: String,
    kind: SourceKind,
    pid: Option<i32>,
}

fn selected_first(ids: impl Iterator<Item = String>, selected: Option<&str>) -> Vec<String> {
    let mut ids: Vec<String> = ids.collect();
    if let Some(at) = selected.and_then(|selected| ids.iter().position(|id| id == selected)) {
        ids[..=at].rotate_right(1);
    }
    ids
}

fn card_glyph(c: &Chrome, card: &Card, size: f32, frame: f32) -> AnyElement {
    let app_icon = card.pid.and_then(|pid| c.host.app_icon_for_pid(pid, size));
    match (card.kind, app_icon) {
        (SourceKind::Window, Some(icon)) => img(icon)
            .size(px(if size > 20.0 { 28.0 } else { 16.0 }))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        (kind, _) => symbol(
            c.host.as_ref(),
            match kind {
                SourceKind::Window => "macwindow",
                SourceKind::Screen => "display",
            },
            size * 0.7,
            frame,
            SymbolWeight::Regular,
            c.p.text_secondary,
        ),
    }
}

fn preview_tokens(c: &Chrome) -> (Hsla, Hsla) {
    let shade = |a: f32| crate::primitives::theme_bridge::neutral_ink(c.p.dark).opacity(a);
    if c.p.dark {
        (shade(0.15), shade(0.05))
    } else {
        (shade(0.12), shade(0.03))
    }
}

#[allow(clippy::too_many_arguments)]
fn source_card(
    c: &Chrome,
    tab: &TabId,
    request: &str,
    card: Card,
    width: f32,
    thumb: Option<Arc<gpui::Image>>,
    selected: bool,
) -> AnyElement {
    let preview_width = width - 2.0 * space::M;
    let preview_height = preview_width * ASPECT;
    let (border, fill) = preview_tokens(c);
    let select_tab = tab.clone();
    let share_tab = tab.clone();
    let request_select = request.to_owned();
    let id = card.id.clone();
    let share_id = card.id.clone();
    let share_host = Arc::clone(c.host);
    let kind = card.kind;
    crate::primitives::list::ListRow::new(
        SharedString::from(format!("share-card:{}", card.id)),
        c.p,
    )
    .label(card.title.clone())
    .selected(selected)
    .on_press_in(|_, _, cx| cx.stop_propagation())
    .on_click(move |event, window, cx| {
        cx.stop_propagation();
        let target = share_card_chain(&request_select, &share_id);
        if crate::click_chain::click(&target, event, window) >= 2 {
            share(
                &share_host,
                &share_tab,
                &request_select,
                kind,
                Some(share_id.clone()),
            );
        } else {
            with_picker(&select_tab, &request_select, |state| {
                let segment = state.segment;
                state.picked.insert(segment, id.clone());
            });
        }
        window.refresh();
    })
    .debug_selector({
        let id = card.id.clone();
        move || format!("share-card:{id}")
    })
    .density(crate::primitives::list::ListRowDensity::Card)
    .w(px(width))
    .flex_col()
    .items_stretch()
    .gap_0()
    .child(
        div()
            .w(px(preview_width))
            .h(px(preview_height))
            .rounded(px(radius::badge()))
            .border(px(0.5))
            .border_color(border)
            .bg(fill)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .map(|this| match thumb {
                Some(image) => this.child(
                    img(image)
                        .w(px(preview_width))
                        .h(px(preview_height))
                        .rounded(px(radius::badge()))
                        .object_fit(ObjectFit::Cover),
                ),
                None => this.child(card_glyph(c, &card, 32.0, 28.0)),
            }),
    )
    .child(
        div()
            .mt(px(space::S))
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(card_glyph(c, &card, 16.0, 16.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TypeSize::Small.points()))
                    .child(SharedString::from(card.title)),
            ),
    )
    .into_any_element()
}

pub(crate) fn share_card_chain(request: &str, card: &str) -> String {
    format!("share-card:{request}:{card}")
}

fn share(
    host: &Arc<dyn UiHost>,
    tab: &TabId,
    request: &str,
    kind: SourceKind,
    picked: Option<String>,
) {
    let Some(id) = picked else {
        return;
    };
    ardia_telemetry::counts::count(match kind {
        SourceKind::Window => "shares_picked_window",
        SourceKind::Screen => "shares_picked_screen",
    });
    host.screen_share_command(crate::host::ScreenShareCommand::AnswerRequest {
        tab: tab.clone(),
        request: request.to_owned(),
        source: Some(id),
    });
}

thread_local! {
    static MISSING_NOTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub fn share_picker(c: &Chrome, tab: &TabId) -> Option<AnyElement> {
    let request = c.host.display_request(tab)?;
    let p = c.p;
    let page = c.layout.page();
    let width = WIDTH.min(page.w - 24.0).max(0.0);
    let columns = columns_for(width);
    let card_w = card_width(width, columns);
    let (segment, picked) = with_picker(tab, &request.id, |s| (s.segment, s.picked.clone()));
    let allowed = c.host.screen_recording_allowed();
    if !allowed
        && MISSING_NOTED
            .with(|noted| noted.replace(Some(request.id.clone())))
            .as_ref()
            != Some(&request.id)
    {
        ardia_telemetry::counts::count("share_picker_screen_recording_missing");
    }
    let sources = if allowed {
        c.host.display_sources()
    } else {
        Vec::new()
    };
    let cards: Vec<Card> = sources
        .iter()
        .filter(|s| s.kind == segment)
        .map(|s| Card {
            id: s.id.clone(),
            title: match (s.name.is_empty(), s.app.is_empty()) {
                (false, _) => s.name.clone(),
                (true, false) => s.app.clone(),
                (true, true) => "Window".into(),
            },
            kind: s.kind,
            pid: s.pid,
        })
        .collect();
    let mut selected = picked.get(&segment).cloned();
    if cards.len() == 1 && allowed && selected.as_deref() != Some(cards[0].id.as_str()) {
        selected = Some(cards[0].id.clone());
        let lone = cards[0].id.clone();
        with_picker(tab, &request.id, |s| {
            s.picked.insert(segment, lone);
        });
    }
    let thumbs = if allowed {
        let ids = selected_first(
            cards.iter().map(|card| card.id.clone()),
            selected.as_deref(),
        );
        c.host.display_thumbnails(&ids, THUMB_WIDTH, &request.id)
    } else {
        HashMap::new()
    };
    let cancel_host = Arc::clone(c.host);
    let cancel_tab = tab.clone();
    let cancel_request = request.id.clone();
    let share_host = Arc::clone(c.host);
    let share_tab = tab.clone();
    let share_request = request.id.clone();
    let share_pick = selected
        .clone()
        .filter(|id| cards.iter().any(|card| card.id == *id));
    let segment_tab = tab.clone();
    let segment_request = request.id.clone();
    let order: Vec<String> = cards.iter().map(|card| card.id.clone()).collect();
    with_picker(tab, &request.id, |state| {
        state.order = order;
        state.columns = columns;
    });
    let body = if !allowed {
        let host = Arc::clone(c.host);
        div()
            .px(px(panel::INSET))
            .pt(px(space::XS))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(
                div()
                    .text_size(px(TypeSize::Small.points()))
                    .text_color(p.text_secondary)
                    .child(crate::i18n::t("To share a window or your entire screen, turn on Ardia in System Settings › Privacy & Security › Screen Recording, then quit and reopen Ardia.")),
            )
            .child(
                div().flex().child(
                    div().debug_selector(|| "share-open-settings".into()).child(
                        PushButton::new("share-open-settings", "Open System Settings", p)
                            .kind(ButtonKind::Link)
                            .on_click(move |_, _, _| {
                                ardia_telemetry::counts::count("share_picker_screen_recording_asked");
                                host.screen_share_command(crate::host::ScreenShareCommand::RequestRecording)
                            }),
                    ),
                ),
            )
            .into_any_element()
    } else if cards.is_empty() {
        div()
            .px(px(panel::INSET))
            .pt(px(space::XS))
            .text_size(px(TypeSize::Small.points()))
            .text_color(p.text_secondary)
            .child("Nothing can be shared right now.")
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_wrap()
            .gap(px(space::M))
            .children(cards.into_iter().map(|card| {
                let is = Some(&card.id) == selected.as_ref();
                let thumb = thumbs.get(&card.id).cloned();
                source_card(c, tab, &request.id, card, card_w, thumb, is)
            }))
            .into_any_element()
    };
    let card = surface("share-picker", width, p)
        .debug_selector(|| "share-picker".into())
        .pb(px(panel::INSET))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(header(
            symbol(
                c.host.as_ref(),
                "rectangle.inset.filled.and.person.filled",
                13.0,
                panel::ICON_SLOT,
                SymbolWeight::Regular,
                p.icon,
            ),
            "Share your screen",
            None,
            p,
        ))
        .child(
            div()
                .px(px(panel::INSET))
                .mt(px(-panel::HEADER_GAP))
                .mb(px(space::XS))
                .text_size(px(TypeSize::Small.points()))
                .text_color(p.text_secondary)
                .child(SharedString::from(subtitle(&request))),
        )
        .child(
            div()
                .debug_selector(|| "share-segments".into())
                .px(px(panel::INSET))
                .mt(px(space::XS))
                .mb(px(space::M))
                .child(
                    SourceKind::ALL
                        .iter()
                        .fold(
                            Segmented::new(
                                "share-segments",
                                SourceKind::ALL
                                    .iter()
                                    .position(|s| *s == segment)
                                    .unwrap_or(0),
                                p,
                            )
                            .label("Share"),
                            |seg, s| seg.option(s.title(), None),
                        )
                        .fill(true)
                        .on_select(move |index, window, _| {
                            with_picker(&segment_tab, &segment_request, |s| {
                                s.segment = SourceKind::ALL[index.min(SourceKind::ALL.len() - 1)]
                            });
                            window.refresh();
                        }),
                ),
        )
        .child(
            div()
                .id("share-sources")
                .max_h(px(LIST_MAX_HEIGHT))
                .overflow_y_scroll()
                .px(px(panel::ROW_INSET))
                .child(body),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::M))
                .px(px(panel::INSET))
                .mt(px(space::L))
                .child(div().flex_1())
                .child(div().debug_selector(|| "share-cancel".into()).child(pill(
                    "share-cancel",
                    "Cancel",
                    p,
                    move |_, _, _| {
                        cancel_host.screen_share_command(
                            crate::host::ScreenShareCommand::AnswerRequest {
                                tab: cancel_tab.clone(),
                                request: cancel_request.clone(),
                                source: None,
                            },
                        )
                    },
                )))
                .child(
                    div().debug_selector(|| "share-confirm".into()).child(
                        PushButton::new("share-confirm", "Share", p)
                            .kind(ButtonKind::Primary)
                            .disabled(share_pick.is_none())
                            .on_click(move |_, _, _| {
                                share(
                                    &share_host,
                                    &share_tab,
                                    &share_request,
                                    segment,
                                    share_pick.clone(),
                                )
                            }),
                    ),
                ),
        );
    let left = crate::window::overlay_stage::centred_left(c.layout, page, width);
    let edge =
        crate::window::caption_buttons::page_top_clear_of_corner(c.layout, left, width, page.y);
    Some(
        div()
            .absolute()
            .left(px(left))
            .top(px(edge + panel::POPOVER_MARGIN))
            .child(crate::primitives::appear::rise(
                gpui::ElementId::Name(format!("share-picker-in:{}", request.id).into()),
                card,
                crate::primitives::appear::Rise::popover(
                    crate::primitives::appear::OriginX::Left,
                    false,
                ),
            ))
            .into_any_element(),
    )
}

crate::window::forget::window_state! {
    static BARS: HashMap<String, Presence<()>>;
    static LAST_BAR: HashMap<String, (TabId, TabId, TabShare)>;
}

pub fn bar_height(window: &str, shown: bool, now: std::time::Instant) -> (f32, bool) {
    let still = motion_clock::still();
    BARS.with(|bars| {
        let mut bars = bars.borrow_mut();
        let first_seen = !bars.contains_key(window);
        let bar = bars.entry(window.to_owned()).or_default();
        let height = SHARE_BAR_HEIGHT * bar.amount(shown, now, still || first_seen);
        let bars_moving = bar.running(now) || crate::bookmarks_bar::fit::sliding(window, now);
        (height, bars_moving)
    })
}

fn share_bar_label(is_shared: bool, host: &str, strong: Hsla) -> gpui::StyledText {
    let what = if is_shared { "this tab" } else { "another tab" };
    let lead = "Sharing ";
    let text = format!("{lead}{what} with {host}");
    let bold = gpui::HighlightStyle {
        font_weight: Some(FontWeight::SEMIBOLD),
        color: Some(strong),
        ..Default::default()
    };
    gpui::StyledText::new(text).with_highlights([(lead.len()..lead.len() + what.len(), bold)])
}

pub fn share_bar(c: &Chrome, tab: &TabId) -> Option<AnyElement> {
    let window = c.window.id.as_str().to_owned();
    let (capturer, share) = match c.host.share_bar(tab) {
        Some(found) => {
            LAST_BAR.with(|last| {
                last.borrow_mut()
                    .insert(window, (tab.clone(), found.0.clone(), found.1.clone()))
            });
            found
        }
        None => LAST_BAR.with(|last| {
            last.borrow()
                .get(&window)
                .filter(|(shown, _, _)| shown == tab)
                .map(|(_, capturer, share)| (capturer.clone(), share.clone()))
        })?,
    };
    let p = c.p;
    let is_shared = share.captured == *tab;
    let host = display_host(&share.origin);
    let border = p.panel_border;
    let action = {
        let host_ref = Arc::clone(c.host);
        let capturer = capturer.clone();
        let shown = share.clone();
        let tab = tab.clone();
        if is_shared {
            pill("share-stop", "Stop Sharing", p, move |_, _, _| {
                host_ref.screen_share_command(crate::host::ScreenShareCommand::StopSharing {
                    capturer: capturer.clone(),
                    share: shown.clone(),
                })
            })
        } else {
            div()
                .debug_selector(|| "share-instead".into())
                .child(primary_pill(
                    "share-instead",
                    "Share This Tab Instead",
                    p,
                    move |_, _, _| {
                        host_ref.screen_share_command(
                            crate::host::ScreenShareCommand::ShareInstead {
                                capturer: capturer.clone(),
                                share: shown.clone(),
                                tab: tab.clone(),
                            },
                        )
                    },
                ))
                .into_any_element()
        }
    };
    let dismiss_host = Arc::clone(c.host);
    let dismiss_tab = tab.clone();
    let dismiss_share = share;
    Some(
        div()
            .debug_selector(|| "share-bar".into())
            .h(px(SHARE_BAR_HEIGHT))
            .flex()
            .items_center()
            .gap(px(space::ML))
            .pl(px(space::L))
            .pr(px(space::M))
            .border_b(px(0.5))
            .border_color(border)
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .rounded_full()
                    .bg(p.destructive)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol(
                        c.host.as_ref(),
                        "rectangle.inset.filled",
                        9.0,
                        14.0,
                        SymbolWeight::Bold,
                        crate::primitives::theme_bridge::hsla(
                            ardia_theme::tokens::media::FOREGROUND,
                        ),
                    )),
            )
            .child(
                div()
                    .debug_selector(|| "share-bar-label".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TypeSize::Body.points()))
                    .text_color(p.text_secondary)
                    .child(share_bar_label(is_shared, &host, p.text)),
            )
            .child(action)
            .child(pill("share-dismiss", "Dismiss", p, move |_, _, _| {
                dismiss_host.screen_share_command(crate::host::ScreenShareCommand::DismissBar {
                    capturer: capturer.clone(),
                    share: dismiss_share.clone(),
                    tab: dismiss_tab.clone(),
                })
            }))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> DisplayRequest {
        DisplayRequest {
            id: "r".into(),
            origin: "https://meet.example".into(),
            frame_origin: "https://meet.example".into(),
        }
    }

    #[test]
    fn the_selected_source_asks_for_its_thumbnail_first() {
        let ids = || (0..300).map(|i| format!("window:{i}:0"));
        let ordered = selected_first(ids(), Some("window:280:0"));
        assert_eq!(ordered.len(), 300);
        assert_eq!(ordered[0], "window:280:0");
        assert_eq!(ordered[1], "window:0:0");
        assert_eq!(ordered[280], "window:279:0");
        assert_eq!(ordered[281], "window:281:0");
        assert_eq!(selected_first(ids(), None), ids().collect::<Vec<_>>());
        assert_eq!(
            selected_first(ids(), Some("window:gone:0")),
            ids().collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_picker_lays_out_like_the_old_one() {
        assert_eq!(columns_for(600.0), 3);
        assert_eq!(columns_for(500.0), 2);
        assert_eq!(
            card_width(600.0, 3),
            ((600.0 - 12.0 - 16.0) / 3.0f32).floor()
        );
    }

    #[test]
    fn subtitles_say_who_sees() {
        assert_eq!(
            subtitle(&request()),
            "meet.example will see what you choose."
        );
        let mut framed = request();
        framed.frame_origin = "https://widget.example".into();
        assert_eq!(receiver(&framed), "widget.example, a frame on this page,");
    }

    #[test]
    fn share_glyphs_draw_without_sf_symbols() {
        for name in [
            "display",
            "macwindow",
            "rectangle.inset.filled",
            "rectangle.inset.filled.and.person.filled",
        ] {
            crate::icon_picker::symbols::assert_draws_own_bundled_glyph(name);
        }
    }
}
