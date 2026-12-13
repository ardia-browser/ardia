use crate::msg::Msg;
use crate::primitives::{
    a11y::Accessible,
    controls::{ButtonKind, IconButton, PushButton},
    favicon::render_favicon,
    icons::{Icon, icon},
    tokens::{line_height, radius, space, type_size},
};
use crate::scale::px;
use crate::sidebar::{group_list, tab_switcher};
use crate::window::chrome::{Chrome, display_title};
use ardia_state::{GroupId, TabId};
use gpui::{AnyElement, FontWeight, div, prelude::*};
use std::collections::HashMap;

pub type Activities = HashMap<GroupId, Activity>;

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub session: String,
    pub plan: String,
    pub steps: Vec<(TabId, String)>,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActivityControl {
    Stop,
    TakeOver,
    Dismiss,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Working,
    Stopped,
    Complete,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Stopped => "Stopped",
            Self::Complete => "Complete",
        }
    }
}

pub fn page(c: &Chrome) -> Option<AnyElement> {
    let id = c.ui.activity_page.as_ref()?;
    let group = c.state.group(id.as_str())?;
    if group.window_id != c.window.id
        || group.profile_id != c.window.profile_id
        || c.layout.page_full_screen
    {
        return None;
    }
    let activity = c.ui.activities.as_ref()?.get(id)?;
    let rect = c.layout.page();
    let p = c.p;
    let compact = rect.w < 660.;
    let margin = if compact { space::XL } else { space::HUGE };
    let width = (rect.w - margin * 2.).max(0.);
    let left = if compact {
        width
    } else {
        (width * 0.30).clamp(210., 340.)
    };
    let right = if compact {
        width
    } else {
        width - left - space::HUGE
    };
    let gap = space::XXL;
    let columns = if right >= 480. { 2 } else { 1 };
    let tile = (right - gap * (columns - 1) as f32) / columns as f32;
    let working = activity.phase == Phase::Working;
    let tint = match activity.phase {
        Phase::Working => p.accent,
        Phase::Complete => p.success,
        Phase::Stopped => p.text_secondary,
    };
    let caption = || {
        div()
            .text_size(px(type_size::small()))
            .line_height(px(line_height::small()))
            .text_color(p.text_secondary)
    };
    let heading = || {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(type_size::title()))
            .line_height(px(line_height::title()))
    };
    let control = |label: &'static str, command| {
        PushButton::new(label, label, p).on_click(c.emit.click(Msg::EndActivity(
            id.clone(),
            activity.session.clone(),
            command,
        )))
    };
    let status = || {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(div().size(px(space::S)).rounded_full().bg(tint))
            .child(caption().child(activity.phase.label()))
    };
    let header = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::L))
        .child(
            IconButton::new("close-activity", Icon::ChevronLeft, p)
                .label("Back")
                .tooltip("Back", p)
                .on_click(c.emit.click(Msg::ActivityPage(None))),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(if compact {
                    type_size::large()
                } else {
                    type_size::display()
                }))
                .font_weight(FontWeight::SEMIBOLD)
                .child(group_list::label_of(c, group)),
        )
        .when(!compact, |el| el.child(status()))
        .child(div().flex_1())
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(space::M))
                .when(working, |el| {
                    el.child(control("Stop", ActivityControl::Stop).icon(Icon::StopCircle))
                        .child(
                            control("Take over", ActivityControl::TakeOver)
                                .kind(ButtonKind::Primary),
                        )
                })
                .when(!working, |el| {
                    el.child(control("Dismiss", ActivityControl::Dismiss))
                }),
        );
    let actions = activity
        .steps
        .iter()
        .rev()
        .filter_map(|(tab, action)| {
            if !group.tab_ids.contains(tab) {
                return None;
            }
            let tab = c.state.tab(tab.as_str())?;
            let domain = ardia_state::omnibox::url::host_of(&tab.url);
            Some((
                action,
                if domain.is_empty() {
                    display_title(tab)
                } else {
                    domain
                },
            ))
        })
        .collect::<Vec<_>>();
    let mut log = div()
        .flex()
        .flex_col()
        .gap(px(space::L))
        .child(heading().child("Activity"));
    if actions.is_empty() {
        log = log.child(caption().child("No actions yet"));
    }
    let timeline = actions.iter().enumerate().map(|(i, (action, source))| {
        let latest = working && i == 0;
        div()
            .flex()
            .flex_none()
            .gap(px(space::L))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(space::XS))
                    .gap(px(space::XS))
                    .child(
                        div()
                            .size(px(space::L))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .when(latest, |el| el.bg(p.accent.alpha(0.2)))
                            .child(div().size(px(space::S)).rounded_full().bg(if latest {
                                p.accent
                            } else {
                                p.text_tertiary
                            })),
                    )
                    .when(i + 1 < actions.len(), |el| {
                        el.child(div().w(px(1.)).flex_1().bg(p.divider))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::XXS))
                    .pb(px(space::XL))
                    .child(
                        div()
                            .line_height(px(line_height::PROSE_BODY))
                            .child((*action).clone()),
                    )
                    .child(caption().truncate().child(source.clone())),
            )
    });
    let plan = div()
        .id("activity-log")
        .w(px(left))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(space::HUGE))
        .when(!compact, |el| el.h_full().overflow_y_scroll())
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::ML))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(heading().child("Plan"))
                        .when(compact, |el| el.child(status())),
                )
                .child(
                    div()
                        .line_height(px(line_height::large()))
                        .text_color(p.text_secondary)
                        .child(activity.plan.clone()),
                ),
        )
        .child(
            log.flex_none()
                .child(div().flex().flex_col().children(timeline)),
        );
    let colors = tab_switcher::switcher_colors(c.look.dark);
    let current = activity
        .steps
        .last()
        .filter(|_| working)
        .map(|(tab, _)| tab);
    let mut tiles = group.tab_ids.iter().filter_map(|id| {
        let tab = c.state.tab(id.as_str())?;
        let full_title = display_title(tab);
        let title = full_title
            .split_once(" - ")
            .filter(|(left, right)| left == right)
            .map_or_else(|| full_title.clone(), |(left, _)| left.to_owned());
        let domain = ardia_state::omnibox::url::host_of(&tab.url);
        let active = current == Some(id);
        let preview = tab_switcher::render_pane_shot(
            c,
            tab,
            &colors,
            c.host.tab_picture(id),
            radius::chrome(),
        );
        Some(
            div()
                .id(gpui::SharedString::from(format!(
                    "activity-{}",
                    id.as_str()
                )))
                .a11y_button(full_title)
                .w(px(tile))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::ML))
                .cursor_pointer()
                .group("activity-tile")
                .on_click(c.emit.click(Msg::SwitchToTab(id.clone())))
                .child(
                    div()
                        .flex()
                        .h(px((tile * 0.56).clamp(96., 280.)))
                        .rounded(px(radius::panel()))
                        .border_1()
                        .border_color(if active { p.accent } else { p.card_edge })
                        .bg(if active {
                            p.accent.alpha(0.18)
                        } else {
                            p.group_fill
                        })
                        .p(px(space::XXS))
                        .group_hover("activity-tile", |el| el.border_color(p.accent))
                        .child(preview),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .px(px(space::XS))
                        .gap(px(space::ML))
                        .child(render_favicon(&c.favicon(tab), space::XL, p))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(space::XXS))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(title),
                                )
                                .child(caption().truncate().child(domain)),
                        )
                        .child(icon(Icon::ArrowUpRight, space::L, p.text_tertiary)),
                ),
        )
    });
    let rows = std::iter::from_fn(|| {
        let first = tiles.next()?;
        Some(
            div()
                .flex_none()
                .flex()
                .gap(px(gap))
                .child(first)
                .children(tiles.by_ref().take(columns - 1)),
        )
    });
    let grid = div()
        .id("activity-grid")
        .w(px(right))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(space::XXL))
        .when(!compact, |el| el.h_full().overflow_y_scroll())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::M))
                .child(heading().child("Tabs"))
                .child(caption().child(group.tab_ids.len().to_string())),
        )
        .children(rows);
    let shell = div()
        .id("group-activity")
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
        .occlude()
        .overflow_hidden()
        .rounded(px(radius::chrome()))
        .bg(p.card.alpha(1.))
        .text_color(p.text)
        .text_size(px(type_size::body()))
        .flex()
        .flex_col()
        .p(px(margin))
        .gap(px(space::XXXL))
        .child(header)
        .child(div().flex_none().h(px(1.)).bg(p.divider))
        .child(
            div()
                .id("activity-body")
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(space::HUGE))
                .when(compact, |el| el.flex_col().overflow_y_scroll())
                .child(plan)
                .child(grid),
        );
    Some(shell.into_any_element())
}
