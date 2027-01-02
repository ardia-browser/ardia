use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, Context, Entity, MouseButton, ParentElement, SharedString, Styled, Window,
    div, prelude::*,
};
use state::settings::TabSwitcherView;
use state::splits::MAX_SPLIT_PANES;
use state::tabs::Tab;
use state::{BrowserState, TabId};

use super::tab_switcher::{MAX_ASKED_CARDS, SHOT_ASPECT, SwitcherColors};
use super::{search_tabs, tab_switcher};
use crate::look::Palette;
use crate::msg::Msg;
use crate::primitives::a11y::{Accessible, InSet, Role};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::{ListRow, ListRowDensity, divider};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input};
use crate::primitives::tokens::{space, type_size};
use crate::primitives::virtual_list::{self, VirtualItem, virtual_list};
use crate::scale::{points, px};
use crate::window::browser_window::BrowserWindowView;
use crate::window::chrome::Chrome;

pub const MIN_CARD: f32 = 220.0;
pub const MAX_COLUMNS: usize = 6;
pub const EDGE: f32 = space::HUGE;
pub const PAD: f32 = space::XL;
pub const GAP: f32 = space::M;
const LABEL: f32 = 30.0;
const MAX_PICTURES: usize = MAX_ASKED_CARDS * MAX_SPLIT_PANES;

struct Overview {
    input: Entity<TextInput>,
    query: String,
    selected: usize,
    columns: usize,
    reveal: bool,
    _blur: gpui::Subscription,
    _arrows: gpui::Subscription,
}

crate::window::forget::window_state! {
    static OPEN: HashMap<String, Overview>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub card: f32,
    pub row: f32,
}

pub fn grid(width: f32) -> Grid {
    let fits = ((width + GAP) / (MIN_CARD + GAP)).floor().max(1.0) as usize;
    let columns = fits.min(MAX_COLUMNS);
    let card = ((width - (columns - 1) as f32 * GAP) / columns as f32).max(1.0);
    let shot = (card - 2.0 * space::M) / SHOT_ASPECT;
    Grid {
        columns,
        card,
        row: (shot + LABEL + 2.0 * space::M).round(),
    }
}

pub fn listed(state: &BrowserState, window: &str, query: &str) -> Vec<TabId> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut seen = HashSet::new();
    super::model::shared_sections(state, window)
        .ordered_open_tabs()
        .into_iter()
        .filter(|id| seen.insert(id.clone()))
        .filter(|id| {
            state.tab(id.as_str()).is_some_and(|tab| {
                let text = format!("{} {}", tab.display_title(), tab.url).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
        })
        .collect()
}

pub fn moved(selected: usize, delta: isize, count: usize) -> usize {
    let target = selected as isize + delta;
    if (0..count as isize).contains(&target) {
        target as usize
    } else {
        selected
    }
}

pub fn is_open(window: &str) -> bool {
    OPEN.with(|open| open.borrow().contains_key(window))
}

pub fn close(window: &str) {
    if OPEN.with(|open| open.borrow_mut().remove(window)).is_some() {
        virtual_list::forget(&list_key(window));
    }
}

pub(super) fn restyle(window: &str, p: &Palette, cx: &mut App) {
    if let Some(input) = with(window, |open| open.input.clone()) {
        let style = search_tabs::field_style(p);
        input.update(cx, |input, cx| input.set_style(style, cx));
    }
}

fn list_key(window: &str) -> String {
    format!("tab-overview:{window}")
}

fn row_key(row: usize) -> SharedString {
    format!("row:{row}").into()
}

fn with<R>(window: &str, act: impl FnOnce(&mut Overview) -> R) -> Option<R> {
    OPEN.with(|open| open.borrow_mut().get_mut(window).map(act))
}

fn select(state: &BrowserState, window: &str, delta: impl FnOnce(usize) -> isize) {
    with(window, |open| {
        let count = listed(state, window, &open.query).len();
        open.selected = moved(open.selected, delta(open.columns), count);
        open.reveal = true;
    });
}

fn chosen(state: &BrowserState, window: &str) -> Option<TabId> {
    with(window, |open| {
        listed(state, window, &open.query)
            .into_iter()
            .nth(open.selected)
    })?
}

pub fn toggle(view: &BrowserWindowView, window: &mut Window, cx: &mut Context<BrowserWindowView>) {
    let key = view.window_id.as_str().to_owned();
    let was_open = is_open(&key);
    search_tabs::close(&key);
    cx.notify();
    if was_open {
        return;
    }
    let style = search_tabs::field_style(&view.look.p);
    let input = cx.new(|cx| TextInput::new("Search Tabs", cx));
    input.update(cx, |input, cx| input.set_style(style, cx));
    let events_key = key.clone();
    cx.subscribe_in(
        &input,
        window,
        move |view: &mut BrowserWindowView, input, event: &InputEvent, window, cx| {
            let key = events_key.as_str();
            match event {
                InputEvent::Changed { .. } => {
                    let query = input.read(cx).text().to_owned();
                    with(key, |open| {
                        open.query = query;
                        open.selected = 0;
                        open.reveal = true;
                    });
                }
                InputEvent::Up => select(&view.state, key, |columns| -(columns as isize)),
                InputEvent::Down => select(&view.state, key, |columns| columns as isize),
                InputEvent::Submit(_) => {
                    if let Some(tab) = chosen(&view.state, key) {
                        close(key);
                        view.handle(Msg::SwitchToTab(tab), window, cx);
                    }
                }
                InputEvent::Cancel => close(key),
                InputEvent::Tab => {}
            }
            cx.notify();
        },
    )
    .detach();
    let blur_key = key.clone();
    let focus = gpui::Focusable::focus_handle(input.read(cx), cx);
    let blur = cx.on_blur(&focus, window, move |_, _, cx| {
        close(&blur_key);
        cx.notify();
    });
    let arrows_key = key.clone();
    let this = cx.weak_entity();
    let own_window = window.window_handle().window_id();
    let arrows = cx.intercept_keystrokes(move |event, window, cx| {
        let step = match event.keystroke.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return,
        };
        if window.window_handle().window_id() != own_window || event.keystroke.modifiers.modified()
        {
            return;
        }
        cx.stop_propagation();
        this.update(cx, |view, cx| {
            select(&view.state, &arrows_key, |_| step);
            cx.notify();
        })
        .ok();
    });
    let active = view.state.active_tab(&key).map(|tab| tab.id.clone());
    let selected = listed(&view.state, &key, "")
        .iter()
        .position(|id| Some(id) == active.as_ref())
        .unwrap_or(0);
    let overview = Overview {
        input: input.clone(),
        query: String::new(),
        selected,
        columns: 1,
        reveal: true,
        _blur: blur,
        _arrows: arrows,
    };
    OPEN.with(|open| open.borrow_mut().insert(key, overview));
    telemetry::counts::count("tab_overview_opens");
    focus_input(&input, window, cx);
}

fn card(
    c: &Chrome,
    tab: &Tab,
    index: usize,
    selected: bool,
    grid: Grid,
    colors: &SwitcherColors,
    asked: &std::cell::Cell<usize>,
) -> AnyElement {
    let thumbnails = c.state.settings.tab_switcher_view == TabSwitcherView::Thumbnails;
    let picture = (thumbnails && asked.get() < MAX_PICTURES && !tab.page.is_asleep())
        .then(|| {
            asked.set(asked.get() + 1);
            c.host.tab_picture(&tab.id)
        })
        .flatten();
    let key = c.window.id.as_str().to_owned();
    let emit = c.emit.clone();
    let id = tab.id.clone();
    let corner = theme::tokens::concentric(theme::tokens::radius::card(), space::M);
    ListRow::new(super::tab_row::row_id("tab-overview", tab.id.as_str()), c.p)
        .density(ListRowDensity::Card)
        .label(crate::window::chrome::display_title(tab))
        .selected(selected)
        .a11y_set_item(index)
        .on_click(move |_, window, cx| {
            close(&key);
            emit.send(Msg::SwitchToTab(id.clone()), window, cx);
            window.refresh();
        })
        .debug_selector(move || format!("tab-overview:{index}"))
        .flex_none()
        .flex_col()
        .gap(px(0.0))
        .w(px(grid.card))
        .h(px(grid.row))
        .child(
            div()
                .w_full()
                .flex_1()
                .min_h_0()
                .flex()
                .child(tab_switcher::pane_shot(
                    c,
                    tab,
                    colors,
                    picture,
                    [corner, corner],
                )),
        )
        .child(
            div()
                .w_full()
                .h(px(LABEL))
                .flex()
                .items_end()
                .child(tab_switcher::pane_label(c, tab, c.p.text, colors)),
        )
        .into_any_element()
}

pub fn layer(c: &Chrome) -> Option<AnyElement> {
    let key = c.window.id.as_str().to_owned();
    if !is_open(&key) {
        return search_tabs::panel(c);
    }
    let width = (c.layout.width - 2.0 * EDGE).max(MIN_CARD);
    let grid = grid(width - 2.0 * PAD);
    let (input, query, selected, reveal) = with(&key, |open| {
        open.columns = grid.columns;
        let reveal = std::mem::take(&mut open.reveal);
        (
            open.input.clone(),
            open.query.clone(),
            open.selected,
            reveal,
        )
    })?;
    let tabs = listed(c.state, &key, &query);
    let selected = selected.min(tabs.len().saturating_sub(1));
    with(&key, |open| open.selected = selected);
    let list = list_key(&key);
    let scroll = virtual_list::owned_scroll_handle(list.clone(), &key);
    let height = c.layout.height - 2.0 * EDGE;
    if reveal {
        let row = (selected / grid.columns) as f32 * (grid.row + GAP);
        let view = height - search_tabs::FIELD_ROW - 2.0 * PAD;
        let top = -points(scroll.offset().y);
        if let Some(target) = virtual_list::scroll_target(row, grid.row, top, view) {
            scroll.set_offset(gpui::point(gpui::px(0.0), px(-target.max(0.0))));
        }
    }
    let colors = tab_switcher::colors_for(&c.look.panel_look().theme.roles);
    let asked = std::cell::Cell::new(0);
    let rows = virtual_list(list, &scroll)
        .items(
            (0..tabs.len().div_ceil(grid.columns))
                .map(|row| VirtualItem::new(row_key(row), grid.row)),
        )
        .gap(GAP)
        .overscan(0.0)
        .small_list_rows(0)
        .viewport_hint(height)
        .empty(|| {
            div()
                .p(px(PAD))
                .text_size(px(type_size::body()))
                .text_color(c.p.text_tertiary)
                .child(SharedString::from(format!(
                    "No tabs match “{}”",
                    query.trim()
                )))
                .into_any_element()
        })
        .render(|row, _| {
            let first = row * grid.columns;
            div()
                .flex()
                .gap(px(GAP))
                .children(
                    tabs.iter()
                        .enumerate()
                        .skip(first)
                        .take(grid.columns)
                        .filter_map(|(index, id)| {
                            let tab = c.state.tab(id.as_str())?;
                            let selected = index == selected;
                            Some(card(c, tab, index, selected, grid, &colors, &asked))
                        }),
                )
                .into_any_element()
        });
    Some(
        div()
            .id("tab-overview-layer")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c.p.scrim)
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                close(&key);
                window.refresh();
            })
            .children(tab_switcher::retired_picture_sweep(c))
            .child(
                c.p.command_panel("tab-overview", search_tabs::PANEL_RADIUS)
                    .debug_selector(|| "tab-overview".into())
                    .absolute()
                    .top(px(EDGE))
                    .left(px(EDGE))
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex_none()
                            .h(px(search_tabs::FIELD_ROW))
                            .px(px(search_tabs::FIELD_PAD))
                            .flex()
                            .items_center()
                            .gap(px(space::S))
                            .child(icon(Icon::Search, 13.0, c.p.text_secondary))
                            .child(div().flex_1().min_w_0().child(input)),
                    )
                    .child(divider(c.p, false, space::NONE))
                    .child(
                        div()
                            .id("tab-overview-grid")
                            .a11y(Role::List, "Tabs")
                            .a11y_set_size(tabs.len())
                            .flex_1()
                            .min_h_0()
                            .p(px(PAD))
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .child(rows),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fill_the_width_in_at_most_six_columns() {
        for (width, columns) in [(100.0, 1), (500.0, 2), (1200.0, 5), (4000.0, MAX_COLUMNS)] {
            let grid = grid(width);
            assert_eq!(grid.columns, columns, "{width}");
            let filled = columns as f32 * grid.card + (columns - 1) as f32 * GAP;
            assert!((filled - width).abs() < 0.01, "{width}: {filled}");
        }
    }

    #[test]
    fn a_step_past_the_cards_stays_put() {
        assert_eq!(moved(1, 3, 5), 4);
        assert_eq!(moved(3, 3, 5), 3);
        assert_eq!(moved(1, -3, 5), 1);
        assert_eq!(moved(0, 1, 0), 0);
    }
}
