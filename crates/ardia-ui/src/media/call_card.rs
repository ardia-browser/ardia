use ardia_state::tabs::Tab;
use ardia_theme::tokens::space;
use gpui::{AnyElement, Hsla, IntoElement, ParentElement, Styled, div, prelude::*};

use crate::icon_picker::symbols::{SymbolWeight, symbol};
use crate::media::call_controls::{
    CAPTURE_DOT, CARD_BUTTON, DEVICE_GAP, call_mute, call_pip_button, call_status, capture_dot,
    device_group, leave_call,
};
use crate::media::mini_player::{muted, next_elapsed_tick_ms, now_ms, tabular_label};
use crate::media::session::{NowPlaying, Session, format_time};
use crate::media::sidebar_player::{
    ART, ARTIST_HEIGHT, BUTTON, CONTROLS_ROW, ROW_INSET, Reveal, TITLE_HEIGHT, TRAILING_INSET,
    card_width, close_corner_inset,
};
use crate::media::volume::pill_openness;
use crate::primitives::tokens::type_size;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::window::chrome::Chrome;

const MIN_TITLE: f32 = 60.0;
const MARK: f32 = 12.0;

pub fn call_subtitle(tab: &Tab, session: &Session, line_height: f32, color: Hsla) -> AnyElement {
    let host = ardia_state::omnibox::url::host_of(&tab.url);
    let elapsed = format_time(session.now.position_at(now_ms()));
    div()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(type_size::caption()))
                .line_height(px(line_height))
                .text_color(color)
                .child(host),
        )
        .child(div().flex_none().pl(px(space::XXS)).child(tabular_label(
            format!("\u{b7}\u{2009}{elapsed}"),
            ardia_theme::tokens::TypeSize::Caption,
            color,
        )))
        .into_any_element()
}

pub fn call_tick_ms(ticking: bool, now: &NowPlaying) -> Option<u64> {
    ticking
        .then(|| next_elapsed_tick_ms(now.position_at(now_ms()), None, now.rate, false))
        .flatten()
}

pub fn call_status_line(c: &Chrome, tab: &Tab, color: Hsla) -> Option<AnyElement> {
    call_status(call_mute(c, &tab.id).unwrap_or_default(), muted(c, tab)).map(|status| {
        TextRole::Caption
            .apply(div())
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_color(color)
            .child(crate::i18n::t(status))
            .into_any_element()
    })
}

fn mark_icons(c: &Chrome, tab: &Tab) -> Vec<&'static str> {
    let capture = c.host.media_access(&tab.id);
    let mute = call_mute(c, &tab.id).unwrap_or_default();
    let mut marks = Vec::new();
    if capture.microphone && capture.camera && mute.camera && !mute.microphone {
        marks.push("video.slash.fill");
    }
    if muted(c, tab) {
        marks.push("speaker.slash.fill");
    }
    let fixed = ROW_INSET + ART + space::S + CAPTURE_DOT + space::S + BUTTON + close_corner_inset();
    while !marks.is_empty()
        && card_width(c) - fixed - marks.len() as f32 * (MARK + space::XS) < MIN_TITLE
    {
        marks.pop();
    }
    marks
}

pub fn call_marks(c: &Chrome, tab: &Tab, shown: f32) -> Vec<AnyElement> {
    mark_icons(c, tab)
        .into_iter()
        .map(|icon| {
            div()
                .flex_none()
                .overflow_hidden()
                .w(px((MARK + space::XS) * shown))
                .h(px(MARK))
                .opacity(shown)
                .flex()
                .justify_end()
                .child(symbol(
                    c.host.as_ref(),
                    icon,
                    9.0,
                    MARK,
                    SymbolWeight::Regular,
                    c.p.text_secondary,
                ))
                .into_any_element()
        })
        .collect()
}

pub fn call_title(
    c: &Chrome,
    tab: &Tab,
    session: &Session,
    r: Reveal,
    title: impl IntoElement,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .ml(px(space::S))
        .flex()
        .flex_col()
        .relative()
        .top(px(r.title_drop))
        .child(
            div()
                .h(px(TITLE_HEIGHT))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S))
                .child(capture_dot(c, tab))
                .child(div().flex_1().min_w_0().flex().child(title)),
        )
        .child(
            div()
                .debug_selector(|| "sidebar-call-subtitle".into())
                .h(px(ARTIST_HEIGHT))
                .flex()
                .opacity(r.artist)
                .child(call_subtitle(
                    tab,
                    session,
                    ARTIST_HEIGHT,
                    c.p.text_secondary,
                )),
        )
        .into_any_element()
}

pub fn call_controls_row(
    c: &Chrome,
    key: &str,
    motion_key: &str,
    tab: &Tab,
    now: &NowPlaying,
    shown: f32,
    live: bool,
) -> AnyElement {
    let pill_open = pill_openness(key, &tab.id, crate::sidebar::motion_clock::now());
    let pip = call_pip_button(c, key, tab, now, live, motion_key);
    let motion_key = Some(motion_key);
    let devices = 2.0 * CARD_BUTTON + DEVICE_GAP + TRAILING_INSET;
    let speaker_end = ROW_INSET + space::XXS + BUTTON;
    let pip_gap =
        ((card_width(c) - speaker_end - 2.0 * CARD_BUTTON - devices) / 3.0).clamp(0.0, space::XS);
    let (before_leave, after_leave) = if pip.is_some() {
        (speaker_end + CARD_BUTTON + 2.0 * pip_gap, pip_gap)
    } else {
        (ROW_INSET + BUTTON + space::S, space::S)
    };
    div()
        .relative()
        .h(px(CONTROLS_ROW))
        .opacity(shown)
        .child(
            div()
                .absolute()
                .inset_0()
                .pr(px(TRAILING_INSET))
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .opacity(1.0 - pill_open)
                .when_some(
                    leave_call(c, key, tab, now, live, motion_key),
                    |this, leave| {
                        this.child(
                            div()
                                .flex_grow_1()
                                .flex_shrink_1()
                                .flex_basis(px(devices))
                                .min_w(px(before_leave)),
                        )
                        .child(leave)
                        .child(
                            div()
                                .flex_grow_1()
                                .flex_shrink_0()
                                .flex_basis(px(0.0))
                                .min_w(px(after_leave)),
                        )
                    },
                )
                .child(device_group(c, key, tab, live, motion_key)),
        )
        .children(pip.map(|pip| {
            div()
                .absolute()
                .left(px(speaker_end + pip_gap))
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .opacity(1.0 - pill_open)
                .child(pip)
        }))
        .into_any_element()
}
