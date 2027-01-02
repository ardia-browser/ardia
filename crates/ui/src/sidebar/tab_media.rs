use std::sync::Arc;

use gpui::{AnyElement, Div, MouseButton, div, prelude::*};
use state::tabs::Tab;

use crate::look::Palette;
use crate::primitives::controls::{TabControl, tooltip};
use crate::primitives::hover_fill::pressed_scale;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::icon_size;
use crate::scale::px;
use crate::sidebar::row_look;
use crate::sidebar::tab_badge_motion;
use crate::sidebar::tab_row::{
    STATUS_GAP, STATUS_GLYPH_FRAME, SpeakerBadge, TITLE_GAP, animated_speaker_glyph, frame_pump,
    row_id, row_key, speaker_badge,
};
use crate::window::chrome::Chrome;

const JOINED_PIP_PAD: f32 = theme::tokens::space::XXS;

pub(super) fn media_status(c: &Chrome, tab: &Tab) -> Option<AnyElement> {
    let window = c.window.id.as_str();
    let open = c.media_pip_open(&tab.id);
    let mute = state::mute::mute_state(c.state, tab);
    let sound = tab.live.audible || mute.is_some();
    let pip = tab_badge_motion::pip(window, &tab.id, open);
    let speaker = tab_badge_motion::speaker(window, &tab.id, sound, mute.is_some());
    if !pip.visible() && !speaker.visible() {
        return None;
    }
    let joined = pip.presence.min(speaker.presence);
    let selector = row_key("row-media", tab.id.as_str());
    Some(
        div()
            .debug_selector(move || selector.to_string())
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .ml(px(
                -TITLE_GAP + STATUS_GAP * pip.presence.max(speaker.presence)
            ))
            .when(joined > 0.0, |this| {
                this.child(joined_wash(row_look::close_radius(), joined, c.p).inset_0())
            })
            .when(pip.visible(), |this| {
                this.child(pip_half(c, tab, pip, open, joined))
            })
            .when(speaker.visible(), |this| {
                this.child(speaker_half(c, tab, speaker, sound))
            })
            .when(pip.moving || speaker.moving, |this| {
                this.child(frame_pump())
            })
            .into_any_element(),
    )
}

pub(super) fn joined_wash(radius: f32, presence: f32, p: &Palette) -> Div {
    div()
        .absolute()
        .rounded(px(radius))
        .bg(p.toolbar_hover)
        .opacity(presence)
}

fn pip_half(
    c: &Chrome,
    tab: &Tab,
    frame: tab_badge_motion::PipFrame,
    open: bool,
    joined: f32,
) -> AnyElement {
    let (w, h) = STATUS_GLYPH_FRAME;
    let pad = (w - icon_size::L) / 2.0 + JOINED_PIP_PAD * joined;
    let paired = joined > 0.0;
    let selector = row_key("row-pip", tab.id.as_str());
    let host = Arc::clone(c.host);
    let id = tab.id.clone();
    TabControl::action(
        row_id("pip", tab.id.as_str()),
        "Exit Picture in Picture",
        if paired {
            row_look::CLOSE_BOX
        } else {
            c.look.icon_points(h)
        },
        0.,
    )
    .debug_selector(move || selector.to_string())
    .relative()
    .flex_none()
    .w(px(c.points(w + JOINED_PIP_PAD * joined) * frame.presence))
    .pl(px(c.points(pad) * frame.presence))
    .overflow_hidden()
    .when(open, |this| {
        this.tooltip(tooltip("Exit Picture in Picture".into(), c.p))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, _| host.send(crate::HostCommand::ToggleMediaPip(id.clone())))
    })
    .when(open && paired, |this| {
        this.child(TabControl::press_fill(row_look::close_radius(), c.p))
    })
    .child(
        div()
            .flex_none()
            .opacity(frame.presence)
            .scale(frame.scale())
            .child(icon(
                Icon::PictureInPicture,
                c.points(icon_size::L),
                c.p.text_tab,
            )),
    )
    .into_any_element()
}

fn speaker_half(
    c: &Chrome,
    tab: &Tab,
    frame: tab_badge_motion::SpeakerFrame,
    shown: bool,
) -> AnyElement {
    let slot = c.points(row_look::CLOSE_BOX);
    let glyph = animated_speaker_glyph(frame, c.points(icon_size::L), c.p.text_tab);
    let content = if shown {
        speaker_badge(
            c,
            tab,
            SpeakerBadge {
                id: "row-mute",
                size: (row_look::CLOSE_BOX, row_look::CLOSE_BOX),
                radius: row_look::close_radius(),
                backing: None,
            },
            glyph,
        )
        .relative()
        .flex_none()
        .opacity(frame.presence)
        .scale(frame.scale())
        .active(|s| pressed_scale(s, crate::primitives::tokens::press_scale::ICON))
        .into_any_element()
    } else {
        div()
            .flex_none()
            .size(px(slot))
            .flex()
            .items_center()
            .justify_center()
            .opacity(frame.presence)
            .scale(frame.scale())
            .child(glyph)
            .into_any_element()
    };
    div()
        .flex_none()
        .w(px(slot * frame.presence))
        .h(px(slot))
        .when(!shown, |this| this.overflow_hidden())
        .flex()
        .items_center()
        .justify_center()
        .child(content)
        .into_any_element()
}
