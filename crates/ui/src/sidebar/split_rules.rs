use std::rc::Rc;

use gpui::{
    AnyElement, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};
use state::{Action, TabId};

use crate::look::Palette;
use crate::msg::Msg;
use crate::primitives::fade_label::fade_label;
use crate::primitives::favicon::{Favicon, render_favicon};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::icon_size;
use crate::scale::px;
use crate::sidebar::drag;
use crate::sidebar::tab_row::{
    PANE_CLOSE_INSET, PANE_GAP, PANE_ICON, PANE_INSET, PANE_LABEL_GAP, PANE_SPEAKER_PAD, PaneFit,
    fit_pane, pane_speaker_muted, pane_title_size, split_pane_shape,
};
use crate::window::chrome::{Chrome, tab_title};

pub fn pane_close_msg(tab: &TabId, pull_out: bool, empty: bool) -> Msg {
    if pull_out {
        return Msg::Store(Action::RemoveFromSplit { tab: tab.clone() });
    }
    if empty {
        telemetry::counts::count("split_empty_pane_close_clicks");
        return Msg::Store(Action::RemoveEmptySplitPane { tab: tab.clone() });
    }
    Msg::PressTabClose(tab.clone())
}

#[derive(Clone)]
pub struct GhostPane {
    pub title: SharedString,
    pub favicon: Favicon,
    pub fill: Hsla,
    pub speaker_muted: Option<bool>,
    pub fit: PaneFit,
}

#[derive(Clone)]
pub struct GhostPanes {
    pub panes: Rc<Vec<GhostPane>>,
    pub width: f32,
    pub icon: f32,
    pub glyph: f32,
    pub title_size: f32,
}

pub fn ghost_panes(c: &Chrome, ids: &[TabId], pane_width: f32) -> GhostPanes {
    let tones = drag::split_pane_tones(c, true);
    let icon = c.look.icon_points(PANE_ICON);
    let panes = ids
        .iter()
        .filter_map(|id| c.state.tab(id.as_str()))
        .map(|tab| {
            let speaker_muted = pane_speaker_muted(c, tab);
            GhostPane {
                title: tab_title(tab),
                favicon: c.favicon(tab),
                fill: if c.is_active(&tab.id) {
                    tones.selected
                } else {
                    tones.rest
                },
                speaker_muted,
                fit: fit_pane(pane_width, icon, speaker_muted.is_some()),
            }
        })
        .collect();
    GhostPanes {
        panes: Rc::new(panes),
        width: pane_width,
        icon,
        glyph: c.points(icon_size::M),
        title_size: c.points(pane_title_size()),
    }
}

pub fn ghost_pane_chips(panes: &GhostPanes, ink: Hsla, p: &Palette) -> AnyElement {
    let shape = split_pane_shape();
    div()
        .debug_selector(|| "drag-ghost-panes".into())
        .size_full()
        .px(px(PANE_INSET))
        .flex()
        .items_center()
        .gap(px(PANE_GAP))
        .children(panes.panes.iter().map(|pane| {
            ghost_pane(pane, panes, ink, p)
                .flex_1()
                .min_w_0()
                .h(px(shape.height))
                .rounded(px(shape.corner))
                .bg(pane.fill)
        }))
        .into_any_element()
}

pub fn ghost_lifted_pane(panes: &GhostPanes, ink: Hsla, p: &Palette) -> AnyElement {
    div()
        .size_full()
        .children(
            panes
                .panes
                .iter()
                .map(|pane| ghost_pane(pane, panes, ink, p).size_full()),
        )
        .into_any_element()
}

fn ghost_pane(pane: &GhostPane, panes: &GhostPanes, ink: Hsla, p: &Palette) -> gpui::Div {
    let leads = pane.fit.leads;
    div()
        .pl(px(pane.fit.leading))
        .pr(px(PANE_CLOSE_INSET))
        .flex()
        .items_center()
        .when(leads.favicon, |this| {
            this.child(
                div()
                    .flex_none()
                    .mr(px(PANE_LABEL_GAP))
                    .child(render_favicon(&pane.favicon, panes.icon, p)),
            )
        })
        .when_some(
            pane.speaker_muted.filter(|_| leads.speaker),
            |this, muted| this.child(ghost_speaker(panes, muted, ink)),
        )
        .child(div().flex_1().min_w_0().flex().items_center().child(
            fade_label(pane.title.clone(), ink, panes.title_size).weight(FontWeight::NORMAL),
        ))
}

fn ghost_speaker(panes: &GhostPanes, muted: bool, ink: Hsla) -> gpui::Div {
    let (glyph, selector) = if muted {
        (Icon::SpeakerSlash, "drag-ghost-speaker-muted")
    } else {
        (Icon::Speaker, "drag-ghost-speaker")
    };
    div()
        .debug_selector(move || selector.into())
        .flex_none()
        .w(px(panes.icon + PANE_SPEAKER_PAD))
        .h(px(panes.icon))
        .mr(px(PANE_LABEL_GAP))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(glyph, panes.glyph, ink))
}
