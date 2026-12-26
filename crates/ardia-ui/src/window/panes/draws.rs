use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, prelude::*};

use super::{CardSpec, SidebarSpec};
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;
use crate::window::place_at::PlaceAt;

#[derive(Clone, Copy, PartialEq)]
pub struct TabStripSpec {
    pub rect: Rect,
    pub sink: f32,
}

pub fn draw_tab_strip(c: &Chrome, spec: &TabStripSpec, _: &mut Window, _: &mut App) -> AnyElement {
    crate::sidebar::tab_strip::with_selected_sink(spec.sink, || {
        gpui::hot_call!(crate::sidebar::tab_strip::tab_strip, &c.ink(), spec.rect)
    })
}

pub(super) fn stationary(view: gpui::AnyView, clip: Rect, fresh: bool) -> AnyElement {
    let bounds = gpui::Bounds::new(
        gpui::point(px(clip.x), px(clip.y)),
        gpui::size(px(clip.w), px(clip.h)),
    );
    div()
        .id("stationary-dock")
        .absolute()
        .inset_0()
        .child(view.stationary_clip(bounds, fresh))
        .into_any_element()
}

pub fn draw_sidebar(
    c: &Chrome,
    spec: &SidebarSpec,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    crate::sidebar::group_list::motion::with_folds(window, cx, |window| {
        if c.layout.sidebar.is_some() {
            gpui::hot_call!(crate::sidebar::docked_sidebar, c, window, spec.rect)
        } else {
            gpui::hot_call!(crate::sidebar::sidebar_body, c, window)
        }
    })
}

pub fn draw_card(c: &Chrome, spec: &CardSpec, window: &mut Window, cx: &mut App) -> AnyElement {
    let card = spec.card;
    let toolbar_row = spec.toolbar_row;
    let bookmarks_bar = spec.bookmarks_bar;
    let share_bar = spec.share_bar;
    div()
        .id("content-card")
        .debug_selector(|| "content-card".into())
        .place_at(card)
        .rounded(px(c.layout.page_corner_radius()))
        .map(|this| match top_bar_page(c, card) {
            Some(page) => this.child(
                div()
                    .absolute()
                    .left(px(page.x))
                    .top(px(page.y))
                    .w(px(page.w))
                    .h(px(page.h))
                    .map(|fill| crate::content::web_slot::page_corners(c.layout).shape(fill))
                    .continuous_corners()
                    .when_some(
                        c.active
                            .and_then(|tab| crate::content::toolbar::chrome_site_tint(c, tab)),
                        |fill, ground| {
                            fill.bg(crate::primitives::theme_bridge::hsla(ground.opaque()))
                        },
                    ),
            ),
            None => crate::content::split_view::card_fill(this, c, card, c.p.card),
        })
        .when(toolbar_row > 0.0 && !spec.collapsed_toolbar, |this| {
            let surface = c.layout.top_bar().then(|| c.surface());
            let c = surface.as_ref().unwrap_or(c);
            this.child(match c.active {
                Some(tab) if spec.developer_bar => {
                    gpui::hot_call!(crate::content::developer_bar::developer_bar, c, tab, card.w)
                }
                _ => gpui::hot_call!(crate::content::toolbar::toolbar, c, card, None),
            })
        })
        .children(page_outlines(c, card))
        .when(bookmarks_bar > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(toolbar_row))
                    .w(px(card.w))
                    .h(px(bookmarks_bar))
                    .child(crate::chrome_slots::compose(
                        crate::chrome_slots::SlotId::BookmarksBar,
                        c.window.id.as_str(),
                        None,
                        || {
                            gpui::hot_call!(
                                crate::bookmarks_bar::bookmarks_bar,
                                c,
                                card.w,
                                window,
                                cx
                            )
                        },
                    )),
            )
        })
        .when(share_bar > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(toolbar_row + bookmarks_bar))
                    .w(px(card.w))
                    .h(px(share_bar))
                    .overflow_hidden()
                    .children(
                        spec.share_tab.as_ref().and_then(|tab| {
                            gpui::hot_call!(crate::media::share::share_bar, c, tab)
                        }),
                    ),
            )
        })
        .into_any_element()
}

fn outline_ink(c: &Chrome) -> gpui::Hsla {
    use crate::primitives::theme_bridge::{hsla, theme_color};
    let ink = crate::content::toolbar::ink(c);
    let ground = c
        .active
        .and_then(|tab| crate::content::toolbar::chrome_site_tint(c, tab))
        .unwrap_or_else(|| theme_color(c.p.card).over(c.look.theme.window_tint[0].opaque()))
        .opaque();
    hsla(ardia_theme::visible_line(
        theme_color(ink.divider),
        theme_color(ink.text).opaque(),
        &[ground],
    ))
}

fn page_outlines(c: &Chrome, card: Rect) -> Vec<gpui::Div> {
    let Some(shown) = top_bar_page(c, card).map(|shown| clear_of_peek(c, card, shown)) else {
        return Vec::new();
    };
    let split = c.active.and_then(|tab| c.state.split_of(tab.id.as_str()));
    let Some(split) = split else {
        return vec![page_outline(c, shown)];
    };
    let page = c.layout.page();
    crate::content::split_view::visible_pane_rects(c, split, page)
        .into_iter()
        .filter_map(|(tab, pane)| {
            let bar = c.state.tab(tab.as_str()).map_or(0.0, |shown| {
                crate::content::toolbar::lower_pane_bar(c, shown, pane)
            });
            let x = page.x - card.x + pane.x;
            let left = x.max(shown.x);
            let right = (x + pane.w).min(shown.right());
            let top = page.y - card.y + pane.y + bar;
            let height = (pane.h - bar).max(0.0);
            (right > left && height > 0.0).then(|| Rect::new(left, top, right - left, height))
        })
        .map(|pane| page_outline(c, pane))
        .collect()
}

fn page_outline(c: &Chrome, page: Rect) -> gpui::Div {
    let line = crate::content::toolbar::DIVIDER;
    let corners = crate::content::web_slot::page_corners(c.layout);
    crate::content::web_slot::SlotCorners::round(corners.top + line, corners.bottom + line)
        .shape(div())
        .absolute()
        .left(px(page.x - line))
        .top(px(page.y - line))
        .w(px(page.w + 2.0 * line))
        .h(px(page.h + 2.0 * line))
        .border(px(line))
        .debug_selector(|| "top-bar-page-outline".into())
        .border_color(outline_ink(c))
}

fn clear_of_peek(c: &Chrome, card: Rect, shown: Rect) -> Rect {
    let line = crate::content::toolbar::DIVIDER;
    let page = c.layout.page();
    let (left, right) = (shown.x + card.x, shown.right() + card.x);
    let clipped_left = left > page.x + 0.5;
    let clipped_right = right < page.right() - 0.5;
    let x = if clipped_left {
        shown.x + line
    } else {
        shown.x
    };
    let end = if clipped_right {
        shown.right() - line
    } else {
        shown.right()
    };
    Rect::new(x, shown.y, (end - x).max(0.0), shown.h)
}

fn top_bar_page(c: &Chrome, card: Rect) -> Option<Rect> {
    if !c.layout.top_bar() {
        return None;
    }
    let page = c.layout.page();
    let (mut left, mut right) = (page.x, page.right());
    if let Some(peek) = c.layout.peek {
        if c.layout.trailing {
            right = right.min(peek.x);
        } else {
            left = left.max(peek.right());
        }
    }
    Some(Rect::new(
        left - card.x,
        page.y - card.y,
        (right - left).max(0.0),
        page.h,
    ))
}
