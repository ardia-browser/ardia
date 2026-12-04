use std::time::Duration;

use ardia_state::live::LiveState;
use ardia_state::tabs::Tab;
use ardia_state::{Action, TabId, WindowId};
use chrono::{Local, TimeZone, Timelike};
use gpui::{
    Animation, AnimationExt, AnyElement, FontWeight, Hsla, IntoElement, ParentElement,
    SharedString, Styled, div, prelude::*, rgba,
};

use crate::host::UiHost;
use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::scale::px;
use crate::window::layout::ChromeLayout;

use super::card::{AVATAR_SIZE, initials, live_colors};
use super::{
    CalendarCommand, CalendarEvent, CalendarView, Participant, attendees_label, badge_text,
    guests_label, is_calendar_url, is_meeting, join_link, join_title, meeting_countdown,
    related_links, related_links_tooltip, relative_time, tokens,
};

pub const PREVIEW_WIDTH: f32 = 300.0;
pub const JOINABLE_BEFORE_MS: i64 = 10 * 60_000;
pub const ALL_DAY_ROW: f32 = 22.0;
pub const EVENT_BAR: f32 = 3.0;
pub const BADGE_BOTTOM: f32 = -5.0;
pub const BADGE_SPRING_MS: u64 = 300;
pub const ALERT_APPEAR_MS: u64 = 300;

pub fn clock_time(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(t) => {
            let (pm, hour) = t.hour12();
            format!("{hour}:{:02} {}", t.minute(), if pm { "PM" } else { "AM" })
        }
        None => String::new(),
    }
}

pub fn time_range(event: &CalendarEvent) -> String {
    format!("{} – {}", clock_time(event.start), clock_time(event.end))
}

pub fn preview_date(now: i64) -> String {
    Local
        .timestamp_millis_opt(now)
        .single()
        .map(|t| t.format("%a, %b %-d").to_string())
        .unwrap_or_default()
}

fn day_bounds(now: i64) -> (i64, i64) {
    let Some(t) = Local.timestamp_millis_opt(now).single() else {
        return (now, now);
    };
    let midnight = t
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| Local.from_local_datetime(&d).single())
        .map_or(now, |d| d.timestamp_millis());
    (midnight, midnight + 86_400_000 - 1)
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreviewBody {
    SignIn {
        blocked: bool,
    },
    Empty(&'static str),
    Events {
        all_day: Vec<CalendarEvent>,
        timed: Vec<CalendarEvent>,
    },
}

pub fn preview_body(view: &CalendarView, now: i64) -> PreviewBody {
    if !view.access.connected() {
        return PreviewBody::SignIn {
            blocked: view.access.blocked(),
        };
    }
    let (start, end) = day_bounds(now);
    let today: Vec<&CalendarEvent> = view
        .events
        .iter()
        .filter(|e| !e.cancelled && !e.declined && e.start <= end && e.end > start)
        .collect();
    if view.last_fetch.is_none() && view.loading {
        return PreviewBody::Empty("Loading events");
    }
    if view.error.is_some() && view.last_fetch.is_none() {
        return PreviewBody::Empty("Couldn't load events");
    }
    if today.is_empty() {
        return PreviewBody::Empty("No events today");
    }
    let upcoming: Vec<CalendarEvent> = today.into_iter().filter(|e| e.end > now).cloned().collect();
    if upcoming.is_empty() {
        return PreviewBody::Empty("No more events today");
    }
    let (all_day, timed) = upcoming.into_iter().partition(|e| e.all_day);
    PreviewBody::Events { all_day, timed }
}

fn hex_color(text: &str) -> Hsla {
    let digits = text.trim_start_matches('#');
    u32::from_str_radix(digits, 16)
        .ok()
        .filter(|_| digits.len() == 6)
        .map_or_else(
            || rgba(0x8E8E_93FF).into(),
            |v| rgba((v << 8) | 0xFF).into(),
        )
}

fn person(
    p: &Palette,
    who: &Participant,
    colors: &super::card::LiveColors,
    first: bool,
) -> AnyElement {
    let name = if who.name.is_empty() {
        &who.email
    } else {
        &who.name
    };
    div()
        .flex_none()
        .when(!first, |d| d.ml(px(-AVATAR_SIZE * 0.35)))
        .rounded_full()
        .border(px(1.5))
        .border_color(p.popover_fill)
        .child(
            div()
                .size(px(AVATAR_SIZE))
                .rounded_full()
                .bg(colors.avatar_fill)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(AVATAR_SIZE * tokens::AVATAR_SCALE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(initials(name)),
        )
        .into_any_element()
}

pub fn overlapping_avatars(p: &Palette, people: &[&Participant]) -> AnyElement {
    let colors = live_colors(p);
    let shown = people.len().min(3);
    div()
        .flex()
        .items_center()
        .children(
            people
                .iter()
                .take(3)
                .enumerate()
                .map(|(i, who)| person(p, who, &colors, i == 0)),
        )
        .when(people.len() > shown, |d| {
            d.child(
                div()
                    .ml(px(4.))
                    .text_size(px(crate::primitives::tokens::type_size::tiny()))
                    .text_color(p.text_secondary)
                    .child(format!("+{}", people.len() - shown)),
            )
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn join_chip(
    host: &dyn UiHost,
    p: &Palette,
    emit: &Emit,
    id: SharedString,
    title: &str,
    icon: &str,
    primary: bool,
    msg: Msg,
    height: f32,
    radius: f32,
) -> AnyElement {
    let (fill, ink) = if primary {
        (p.text, p.on_go)
    } else {
        (p.url_pill, p.text)
    };
    div()
        .id(id)
        .h(px(height))
        .px(px(8.))
        .rounded(px(radius))
        .bg(fill)
        .when(primary, |d| {
            d.hover(|s| s.opacity(0.85)).active(|s| s.opacity(0.85))
        })
        .when(!primary, move |d| {
            d.hover(move |s| s.bg(p.toolbar_hover))
                .active(move |s| s.bg(p.toolbar_pressed))
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .on_click(emit.click(msg))
        .child(symbol(host, icon, 10.5, 14., SymbolWeight::Semibold, ink))
        .child(
            div()
                .text_size(px(crate::primitives::tokens::type_size::small()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .child(title.to_owned()),
        )
        .into_any_element()
}

pub fn calendar_preview(
    host: &dyn UiHost,
    p: &Palette,
    emit: &Emit,
    window: &WindowId,
    tab: &TabId,
    view: &CalendarView,
    now: i64,
) -> AnyElement {
    let colors = live_colors(p);
    let connected = view.access.connected();
    let header = div()
        .flex()
        .items_center()
        .mb(px(8.))
        .mt(px(-2.))
        .child(
            div()
                .text_size(px(crate::primitives::tokens::type_size::body()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(crate::i18n::t("Today")),
        )
        .child(
            div()
                .ml(px(6.))
                .text_size(px(crate::primitives::tokens::type_size::small()))
                .text_color(p.text_secondary)
                .child(preview_date(now)),
        )
        .child(div().flex_1())
        .when(connected, |d| {
            let refresh = div()
                .id("calendar-refresh")
                .size(px(22.))
                .mr(px(-6.))
                .my(px(-4.))
                .rounded(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(p.toolbar_hover))
                .active(move |s| s.bg(p.toolbar_pressed))
                .tooltip(crate::primitives::controls::tooltip("Refresh".into(), p))
                .on_click(emit.click(Msg::Calendar(CalendarCommand::Refresh)))
                .child(symbol(
                    host,
                    "arrow.clockwise",
                    10.,
                    14.,
                    SymbolWeight::Semibold,
                    p.icon,
                ));
            d.child(if view.loading {
                refresh
                    .with_animation(
                        "calendar-refresh-spin",
                        Animation::new(Duration::from_millis(
                            ardia_theme::motion::SPINNER_PERIOD_MS,
                        ))
                        .repeat(),
                        |d, t| d.opacity(0.6 + 0.4 * (1.0 - t)),
                    )
                    .into_any_element()
            } else {
                refresh.into_any_element()
            })
        });
    let note = |text: String| {
        div()
            .text_size(px(crate::primitives::tokens::type_size::small()))
            .line_height(px(crate::primitives::tokens::line_height::body()))
            .text_color(p.text_secondary)
            .child(text)
    };
    let settings_link = || {
        div()
            .id("calendar-open-settings")
            .text_size(px(crate::primitives::tokens::type_size::small()))
            .text_color(p.accent)
            .cursor_pointer()
            .on_click(emit.click(Msg::Calendar(CalendarCommand::OpenPrivacySettings)))
            .child(crate::i18n::t("Open System Settings"))
    };
    let body: AnyElement = match preview_body(view, now) {
        PreviewBody::SignIn { blocked: true } => div()
            .py(px(4.))
            .child(note(view.request_error.clone().unwrap_or_else(|| "Allow Ardia in System Settings › Privacy & Security › Calendars to see your meetings here.".into())))
            .child(settings_link())
            .into_any_element(),
        PreviewBody::SignIn { blocked: false } => div()
            .py(px(4.))
            .child(
                div()
                    .text_size(px(crate::primitives::tokens::type_size::small()))
                    .line_height(px(crate::primitives::tokens::line_height::body()))
                    .text_color(p.text_secondary)
                    .child(
                        div()
                            .id("calendar-connect")
                            .text_color(p.accent)
                            .cursor_pointer()
                            .when(!view.requesting, |d| d.hover(|s| s.underline()).on_click(emit.click(Msg::Calendar(CalendarCommand::Connect))))
                            .child(if view.requesting { "Connecting…" } else { "Connect your calendar" }),
                    )
                    .child(" to see your meetings here and get alerts before they start."),
            )
            .when_some(view.request_error.clone(), |d, failure| d.child(note(failure)).child(settings_link()))
            .into_any_element(),
        PreviewBody::Empty(text) => div().py(px(6.)).text_size(px(crate::primitives::tokens::type_size::small())).text_color(p.text_secondary).child(text).into_any_element(),
        PreviewBody::Events { all_day, timed } => div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(all_day.iter().map(|e| {
                div()
                    .h(px(ALL_DAY_ROW))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(7.)).rounded(px(2.)).bg(hex_color(&e.color)))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(crate::primitives::tokens::type_size::small())).text_color(p.text_secondary).child(super::alert_title(e).to_owned()))
                    .child(div().text_size(px(crate::primitives::tokens::type_size::caption())).text_color(p.text_tertiary).child(crate::i18n::t("All day")))
            }))
            .children(timed.iter().map(|e| {
                let link = join_link(e);
                let running = e.start <= now;
                let joinable = link.is_some() && is_meeting(e) && now >= e.start - JOINABLE_BEFORE_MS && now < e.end;
                let others: Vec<&Participant> = e.attendees.iter().filter(|a| !a.me).collect();
                div()
                    .id(SharedString::from(format!("calendar-event:{}", e.occurrence)))
                    .py(px(6.))
                    .px(px(4.))
                    .rounded(px(8.))
                    .hover(move |s| s.bg(p.row_hover))
                    .when(e.end <= now, |d| d.opacity(0.5))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .on_click(emit.click(Msg::Store(Action::ActivateTab { tab: tab.clone() })))
                    .child(div().w(px(EVENT_BAR)).self_stretch().rounded(px(EVENT_BAR / 2.)).bg(hex_color(&e.color)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().truncate().text_size(px(crate::primitives::tokens::type_size::body())).font_weight(FontWeight::MEDIUM).text_color(p.text).child(super::alert_title(e).to_owned()))
                            .child(
                                div()
                                    .truncate()
                                    .flex()
                                    .text_size(px(crate::primitives::tokens::type_size::caption()))
                                    .text_color(p.text_secondary)
                                    .child(time_range(e))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if running { colors.now } else { p.text_secondary })
                                            .child(format!(" · {}", if running { "Now".to_owned() } else { relative_time(e.start, now) })),
                                    ),
                            ),
                    )
                    .when(!others.is_empty() && !joinable, |d| d.child(overlapping_avatars(p, &others)))
                    .when_some(link.filter(|_| joinable), |d, (_, provider)| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("calendar-join-tip:{}", e.occurrence)))
                                .tooltip(crate::primitives::controls::tooltip(join_title(Some(provider)).into(), p))
                                .child(join_chip(
                                    host,
                                    p,
                                    emit,
                                    SharedString::from(format!("calendar-join:{}", e.occurrence)),
                                    "Join",
                                    "video.fill",
                                    true,
                                    Msg::Calendar(CalendarCommand::Join {
                                        occurrence: e.occurrence.clone(),
                                        open_all: false,
                                        window: Some(window.clone()),
                                    }),
                                    24.,
                                    ardia_theme::tokens::capsule(24.),
                                )),
                        )
                    })
            }))
            .into_any_element(),
    };
    div()
        .w(px(PREVIEW_WIDTH))
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .into_any_element()
}

pub fn calendar_tab(tab: &Tab) -> bool {
    tab.pin.is_some() && is_calendar_url(tab.pinned_url.as_deref().unwrap_or(&tab.url))
}

pub fn next_meeting_text(
    view: &CalendarView,
    live: &LiveState,
    tab: &Tab,
    now: i64,
) -> Option<String> {
    if !calendar_tab(tab) || !live.calendar.show_time_to_next {
        return None;
    }
    let dismissed: super::DismissedNow = live
        .dismissed_now
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    badge_text(&view.events, now, live.calendar.countdown_lead, &dismissed)
}

fn next_meeting_colors(p: &Palette, text: &str) -> (Hsla, Hsla) {
    if text == "Now" {
        (live_colors(p).now, gpui::white())
    } else {
        (
            crate::sidebar::row_look::sidebar_tokens(p.dark, true).badge,
            p.on_go,
        )
    }
}

pub(crate) fn next_meeting_badge(p: &Palette, text: &str, key: &str) -> AnyElement {
    let colors = live_colors(p);
    let (fill, ink) = next_meeting_colors(p, text);
    div()
        .absolute()
        .bottom(px(BADGE_BOTTOM))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .h(px(14.))
                .px(px(4.))
                .rounded(px(7.))
                .bg(fill)
                .border(px(1.))
                .border_color(colors.badge_ring)
                .flex()
                .items_center()
                .text_size(px(crate::primitives::tokens::type_size::badge()))
                .font_weight(FontWeight::BOLD)
                .text_color(ink)
                .child(text.to_owned()),
        )
        .opacity_group()
        .with_animation(
            SharedString::from(format!("meeting-badge:{key}")),
            Animation::new(Duration::from_millis(BADGE_SPRING_MS))
                .with_easing(|t| ardia_theme::motion::ease_out_cubic(f64::from(t)) as f32),
            |d, t| d.opacity(t),
        )
        .into_any_element()
}

pub fn meeting_time_label(
    p: &Palette,
    live: &LiveState,
    group: &str,
    now: i64,
) -> Option<AnyElement> {
    let meeting = live.meeting_groups.get(group)?;
    let end = meeting.end.filter(|_| meeting.ended_at.is_none());
    let countdown = meeting_countdown(end, now);
    let label = countdown.label?;
    let colors = live_colors(p);
    Some(
        div()
            .mr(px(4.))
            .text_size(px(crate::primitives::tokens::type_size::caption()))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if countdown.urgent {
                colors.now
            } else {
                p.text_secondary
            })
            .child(label)
            .into_any_element(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AlertFrame {
    left: f32,
    top: f32,
    width: f32,
}

fn alert_frame(layout: &ChromeLayout) -> AlertFrame {
    let edge = tokens::ALERT_EDGE;
    let page = layout.page();
    let align_right =
        layout.trailing || layout.layout == ardia_state::model::EffectiveLayout::TopStrip;
    let room = |start: f32, end: f32| end - start - 2.0 * edge;
    let beside_peek = layout
        .peek
        .map(|_| layout.resting_peek())
        .filter(|peek| peek.right() > page.x && peek.x < page.right())
        .map(|peek| {
            if align_right {
                (page.x, page.right().min(peek.x))
            } else {
                (page.x.max(peek.right()), page.right())
            }
        })
        .filter(|(start, end)| room(*start, *end) >= tokens::ALERT_MIN_WIDTH);
    let (start, end) = beside_peek.unwrap_or((page.x, page.right()));
    let width = room(start, end)
        .clamp(tokens::ALERT_MIN_WIDTH, tokens::ALERT_WIDTH)
        .min(room(0.0, layout.width).max(0.0));
    let left = if align_right {
        end - edge - width
    } else {
        start + edge
    };
    AlertFrame {
        left: left.clamp(edge, (layout.width - width - edge).max(edge)),
        top: page.y + edge,
        width,
    }
}

fn alert_dismiss_button(
    host: &dyn UiHost,
    p: &Palette,
    emit: &Emit,
    dismiss: Msg,
    border: f32,
) -> AnyElement {
    let (fill, hover, pressed) = (p.url_pill, p.toolbar_hover, p.toolbar_pressed);
    let inset = tokens::ALERT_CLOSE_INSET - border;
    div()
        .id("meeting-alert-ignore")
        .debug_selector(|| "meeting-alert-ignore".into())
        .absolute()
        .top(px(inset))
        .right(px(inset))
        .size(px(tokens::ALERT_CLOSE_SIZE))
        .rounded(px(tokens::ALERT_CLOSE_RADIUS))
        .bg(fill)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(crate::primitives::controls::tooltip("Ignore".into(), p))
        .on_click(emit.click(dismiss))
        .child(symbol(
            host,
            "xmark",
            9.,
            14.,
            SymbolWeight::Semibold,
            p.text,
        ))
        .into_any_element()
}

fn meeting_alert(
    c: &crate::window::chrome::Chrome,
    view: &CalendarView,
    calendar_tab: Option<TabId>,
    frame: AlertFrame,
    now: i64,
) -> Option<AnyElement> {
    let (host, p, emit, glass) = (c.host.as_ref(), c.p, c.emit, c.look.glass);
    let event = view.alert.as_ref()?;
    let colors = live_colors(p);
    let running = event.start <= now;
    let calendar_name = view
        .calendars
        .iter()
        .find(|c| c.id == event.calendar_id)
        .map(|c| c.title.clone());
    let people: Vec<&Participant> = event.attendees.iter().filter(|a| !a.me).collect();
    let who = attendees_label(event);
    let link = join_link(event);
    let related = related_links(event);
    let join = |open_all: bool| {
        Msg::Calendar(CalendarCommand::Join {
            occurrence: event.occurrence.clone(),
            open_all,
            window: Some(c.window.id.clone()),
        })
    };
    let dismiss = Msg::Calendar(CalendarCommand::Dismiss {
        occurrence: event.occurrence.clone(),
    });
    let actions = div()
        .mt(px(2.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .map(|d| match (&link, &calendar_tab) {
            (Some((_, provider)), _) => d.child(join_chip(
                host,
                p,
                emit,
                "meeting-alert-join".into(),
                join_title(Some(*provider)),
                "video.fill",
                true,
                join(false),
                tokens::ALERT_ACTION_HEIGHT,
                tokens::ALERT_ACTION_RADIUS,
            )),
            (None, Some(tab)) => d.child(
                div()
                    .id("meeting-alert-view")
                    .debug_selector(|| "meeting-alert-view".into())
                    .on_click(emit.click(Msg::Store(Action::ActivateTab { tab: tab.clone() })))
                    .child(join_chip(
                        host,
                        p,
                        emit,
                        "meeting-alert-view-chip".into(),
                        "View Event",
                        "calendar",
                        false,
                        dismiss.clone(),
                        tokens::ALERT_ACTION_HEIGHT,
                        tokens::ALERT_ACTION_RADIUS,
                    )),
            ),
            _ => d,
        })
        .when(link.is_some() && !related.is_empty(), |d| {
            d.child(
                div()
                    .id("meeting-alert-open-all-tip")
                    .tooltip(crate::primitives::controls::tooltip(
                        related_links_tooltip(related.len()).into(),
                        p,
                    ))
                    .child(join_chip(
                        host,
                        p,
                        emit,
                        "meeting-alert-open-all".into(),
                        "Open All and Join",
                        "square.stack",
                        false,
                        join(true),
                        tokens::ALERT_ACTION_HEIGHT,
                        tokens::ALERT_ACTION_RADIUS,
                    )),
            )
        });
    let border = if glass {
        0.0
    } else {
        crate::primitives::controls::POPOVER_BORDER
    };
    Some(
        crate::primitives::controls::glass_panel("meeting-alert", glass, tokens::ALERT_RADIUS, p)
            .debug_selector(|| "meeting-alert".into())
            .absolute()
            .left(px(frame.left))
            .top(px(frame.top))
            .w(px(frame.width))
            .p(px(tokens::ALERT_PADDING - border))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(alert_dismiss_button(host, p, emit, dismiss, border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pr(px(tokens::ALERT_HEADER_RESERVE))
                    .child(
                        div()
                            .size(px(tokens::CALENDAR_DOT))
                            .rounded(px(2.))
                            .bg(hex_color(&event.color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .flex()
                            .text_size(px(crate::primitives::tokens::type_size::caption()))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if running {
                                colors.now
                            } else {
                                p.text_secondary
                            })
                            .child(if running {
                                "Now".to_owned()
                            } else {
                                relative_time(event.start, now)
                            })
                            .when_some(calendar_name, |d, name| {
                                d.child(
                                    div()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(p.text_secondary)
                                        .child(format!(" · {name}")),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(crate::primitives::tokens::type_size::title()))
                            .line_height(px(crate::primitives::tokens::line_height::title()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .line_clamp(2)
                            .child(super::alert_title(event).to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(crate::primitives::tokens::type_size::small()))
                            .text_color(p.text_secondary)
                            .child(time_range(event)),
                    ),
            )
            .when(!people.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(overlapping_avatars(p, &people))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(crate::primitives::tokens::type_size::small()))
                                .text_color(p.text_secondary)
                                .child(if who.is_empty() {
                                    guests_label(event)
                                } else {
                                    who.clone()
                                }),
                        ),
                )
            })
            .child(actions)
            .opacity_group()
            .with_animation(
                SharedString::from(format!("meeting-alert:{}", event.occurrence)),
                Animation::new(Duration::from_millis(ALERT_APPEAR_MS))
                    .with_easing(|t| ardia_theme::motion::ease_out_cubic(f64::from(t)) as f32),
                move |d, t| d.opacity(t).top(px(frame.top - 10.0 * (1.0 - t))),
            )
            .into_any_element(),
    )
}

pub fn tile_badge(c: &crate::window::chrome::Chrome, tab: &Tab) -> Option<AnyElement> {
    if !calendar_tab(tab) {
        return None;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let badge = c
        .host
        .calendar()
        .zip(c.host.live())
        .and_then(|(view, live)| next_meeting_text(&view, &live, tab, now))?;
    Some(
        div()
            .absolute()
            .inset_0()
            .child(next_meeting_badge(c.p, &badge, tab.id.as_str()))
            .into_any_element(),
    )
}

pub fn calendar_card(c: &crate::window::chrome::Chrome, tab: &Tab) -> Option<AnyElement> {
    let live = c.host.live()?;
    if !calendar_tab(tab) || !live.calendar.show_preview {
        return None;
    }
    let view = c.host.calendar()?;
    let theme = &c.look.theme;
    let now = chrono::Utc::now().timestamp_millis();
    Some(
        div()
            .p(px(12.))
            .rounded(px(12.))
            .bg(crate::primitives::theme_bridge::hsla(theme.roles.panel))
            .border(px(0.5))
            .border_color(crate::primitives::theme_bridge::hsla(
                theme.roles.panel_border,
            ))
            .shadow(crate::primitives::controls::panel_shadows(c.p))
            .child(calendar_preview(
                c.host.as_ref(),
                c.p,
                c.emit,
                &c.window.id,
                &tab.id,
                &view,
                now,
            ))
            .into_any_element(),
    )
}

pub fn window_alert(c: &crate::window::chrome::Chrome, front: bool) -> Option<AnyElement> {
    if !front {
        return None;
    }
    let view = c.host.calendar()?;
    view.alert.as_ref()?;
    let now = chrono::Utc::now().timestamp_millis();
    let calendar_tab = c
        .state
        .view_tabs(c.window.id.as_str(), None)
        .into_iter()
        .find(|t| calendar_tab(t))
        .map(|t| t.id.clone());
    meeting_alert(c, &view, calendar_tab, alert_frame(c.layout), now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::CalendarAccess;

    #[test]
    fn the_alert_clears_a_floating_sidebar_where_it_rests() {
        for trailing in [false, true] {
            let sliding = crate::window::layout::floating_for_tests(trailing, 0.5);
            let resting = crate::window::layout::floating_for_tests(trailing, 1.0);
            assert_eq!(alert_frame(&sliding), alert_frame(&resting));
            let rest = resting.peek.expect("a floating sidebar");
            let frame = alert_frame(&resting);
            if trailing {
                assert!(frame.left + frame.width < rest.x);
            } else {
                assert!(frame.left > rest.right());
            }
        }
    }

    fn event(start: i64, end: i64) -> CalendarEvent {
        CalendarEvent {
            occurrence: format!("e@{start}"),
            start,
            end,
            ..CalendarEvent::default()
        }
    }

    #[test]
    fn the_next_meeting_badge_is_opaque_in_both_appearances() {
        let state = crate::mock::fresh_state();
        for (appearance, expected) in [
            (gpui::WindowAppearance::Light, gpui::black()),
            (gpui::WindowAppearance::Dark, gpui::white()),
        ] {
            let p = crate::look::Look::new(&state, "w", appearance).p;
            assert_eq!(next_meeting_colors(&p, "48m"), (expected, p.on_go));
            assert_eq!(next_meeting_colors(&p, "Now").0, live_colors(&p).now);
        }
    }

    #[test]
    fn preview_body_states() {
        let mut view = CalendarView::default();
        assert_eq!(
            preview_body(&view, 0),
            PreviewBody::SignIn { blocked: false }
        );
        view.access = CalendarAccess::Denied;
        assert_eq!(
            preview_body(&view, 0),
            PreviewBody::SignIn { blocked: true }
        );
        view.access = CalendarAccess::Fixture;
        view.loading = true;
        assert_eq!(preview_body(&view, 0), PreviewBody::Empty("Loading events"));
        let now = Local
            .with_ymd_and_hms(2026, 12, 2, 12, 0, 0)
            .unwrap()
            .timestamp_millis();
        view.loading = false;
        view.last_fetch = Some(now);
        assert_eq!(
            preview_body(&view, now),
            PreviewBody::Empty("No events today")
        );
        view.events = vec![event(now - 120_000, now - 60_000)];
        assert_eq!(
            preview_body(&view, now),
            PreviewBody::Empty("No more events today")
        );
        let mut all_day = event(now, now + 60_000);
        all_day.all_day = true;
        view.events = vec![all_day, event(now, now + 60_000)];
        assert!(
            matches!(preview_body(&view, now), PreviewBody::Events { all_day, timed } if all_day.len() == 1 && timed.len() == 1)
        );
    }

    #[test]
    fn clock_and_color() {
        assert!(clock_time(0).ends_with("M"));
        assert_eq!(hex_color("#1A73E8"), Hsla::from(rgba(0x1A73_E8FF)));
    }

    fn layout(
        layout: ardia_state::model::EffectiveLayout,
        trailing: bool,
        dock: f32,
        peek: f32,
        width: f32,
    ) -> crate::window::layout::ChromeLayout {
        crate::window::layout::chrome_layout(crate::window::layout::LayoutInput {
            width,
            height: 900.0,
            layout,
            inset: 9.0,
            sidebar_width: 240.0,
            trailing,
            dock,
            peek,
            compact: false,
            full_screen: false,
            page_full_screen: false,
            has_sidebar: true,
            field_hidden: false,
            window_radius: crate::window::layout::WINDOW_CORNER_RADIUS,
            window_edge_radius: crate::window::layout::WINDOW_CORNER_RADIUS,
        })
    }

    fn assert_near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    fn assert_leading_corner(l: &crate::window::layout::ChromeLayout, start: f32) {
        let f = alert_frame(l);
        let page = l.page();
        assert_near(f.left - start, tokens::ALERT_EDGE);
        assert_near(f.top - page.y, tokens::ALERT_EDGE);
        assert_near(f.width, tokens::ALERT_WIDTH);
    }

    fn assert_trailing_corner(l: &crate::window::layout::ChromeLayout, end: f32) {
        let f = alert_frame(l);
        let page = l.page();
        assert_near(end - (f.left + f.width), tokens::ALERT_EDGE);
        assert_near(f.top - page.y, tokens::ALERT_EDGE);
        assert_near(f.width, tokens::ALERT_WIDTH);
    }

    #[test]
    fn the_alert_sits_one_edge_inset_into_the_pages_leading_corner() {
        use ardia_state::model::EffectiveLayout::{ArcSidebar, Sidebar};
        for kind in [ArcSidebar, Sidebar] {
            let docked = layout(kind, false, 1.0, 0.0, 1400.0);
            assert!(docked.sidebar.is_some());
            assert_leading_corner(&docked, docked.page().x);
            let hidden = layout(kind, false, 0.0, 0.0, 1400.0);
            assert!(hidden.sidebar.is_none() && hidden.peek.is_none());
            assert_leading_corner(&hidden, hidden.page().x);
            let floating = layout(kind, false, 0.0, 1.0, 1400.0);
            let peek = floating.peek.expect("floating sidebar");
            assert!(peek.right() > floating.page().x);
            assert_leading_corner(&floating, peek.right());
        }
        let arc = layout(ArcSidebar, false, 1.0, 0.0, 1400.0);
        assert_eq!(arc.toolbar, 0.0);
        assert_near(alert_frame(&arc).top, arc.card.y + tokens::ALERT_EDGE);
        let classic = layout(Sidebar, false, 1.0, 0.0, 1400.0);
        assert!(classic.toolbar > 0.0);
        assert_eq!(
            alert_frame(&classic).top,
            classic.card.y + classic.toolbar + tokens::ALERT_EDGE
        );
    }

    #[test]
    fn a_right_sidebar_mirrors_the_alert_into_the_trailing_corner() {
        use ardia_state::model::EffectiveLayout::{ArcSidebar, Sidebar};
        for kind in [ArcSidebar, Sidebar] {
            let docked = layout(kind, true, 1.0, 0.0, 1400.0);
            assert_trailing_corner(&docked, docked.page().right());
            let hidden = layout(kind, true, 0.0, 0.0, 1400.0);
            assert_trailing_corner(&hidden, hidden.page().right());
            let floating = layout(kind, true, 0.0, 1.0, 1400.0);
            let peek = floating.peek.expect("floating sidebar");
            assert!(peek.x < floating.page().right());
            assert_trailing_corner(&floating, peek.x);
        }
    }

    #[test]
    fn the_top_strip_puts_the_alert_in_the_pages_right_corner() {
        let strip = layout(
            ardia_state::model::EffectiveLayout::TopStrip,
            false,
            1.0,
            0.0,
            1400.0,
        );
        assert!(strip.strip.is_some());
        assert_trailing_corner(&strip, strip.page().right());
        assert!(alert_frame(&strip).top > strip.strip.expect("strip").bottom());
    }

    #[test]
    fn a_narrow_page_shrinks_the_alert_to_fit_between_equal_edges() {
        use ardia_state::model::EffectiveLayout::ArcSidebar;
        for trailing in [false, true] {
            let narrow = layout(ArcSidebar, trailing, 1.0, 0.0, 520.0);
            let page = narrow.page();
            assert!(page.w < tokens::ALERT_WIDTH + 2.0 * tokens::ALERT_EDGE);
            let f = alert_frame(&narrow);
            assert_near(f.left - page.x, tokens::ALERT_EDGE);
            assert_near(page.right() - (f.left + f.width), tokens::ALERT_EDGE);
        }
    }

    #[test]
    fn a_floating_sidebar_that_leaves_too_little_room_falls_back_to_the_page() {
        use ardia_state::model::EffectiveLayout::ArcSidebar;
        for trailing in [false, true] {
            let tight = layout(ArcSidebar, trailing, 0.0, 1.0, 420.0);
            let peek = tight.peek.expect("floating sidebar");
            let page = tight.page();
            let beside = if trailing {
                peek.x - page.x
            } else {
                page.right() - peek.right()
            };
            assert!(beside - 2.0 * tokens::ALERT_EDGE < tokens::ALERT_MIN_WIDTH);
            let f = alert_frame(&tight);
            assert_near(f.top - page.y, tokens::ALERT_EDGE);
            assert_near(f.width, tokens::ALERT_WIDTH);
            if trailing {
                assert_near(page.right() - (f.left + f.width), tokens::ALERT_EDGE);
            } else {
                assert_near(f.left - page.x, tokens::ALERT_EDGE);
            }
        }
        let tiny = layout(ArcSidebar, false, 1.0, 0.0, 300.0);
        assert_near(alert_frame(&tiny).width, tokens::ALERT_MIN_WIDTH);
        assert_near(
            alert_frame(&tiny).left + alert_frame(&tiny).width,
            tiny.width - tokens::ALERT_EDGE,
        );
    }
}
