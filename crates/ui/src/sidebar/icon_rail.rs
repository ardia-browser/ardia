use std::sync::Arc;

use gpui::{
    AnyElement, IntoElement, MouseButton, ParentElement, SharedString, Styled, div, prelude::*,
};
use state::Action;
use state::GroupPatch;
use state::groups::{GroupColor, TabGroup};
use state::splits::{SplitSlot, SplitView};
use state::tabs::Tab;

use crate::content::find_bar::with_shortcut;
use crate::content::toolbar::tabs_toggle_icon;
use crate::keybindings::hint;
use crate::msg::Msg;
use crate::primitives::controls::{IconButton, TabControl, tooltip_raw};
use crate::primitives::favicon::render_favicon;
use crate::primitives::icons::Icon;
use crate::primitives::tokens::{radius, space};
use crate::scale::px;
use crate::sidebar::model::{Entry, FoldedRows, Sections, entry_height};
use crate::sidebar::tab_row;
use crate::window::chrome::{Chrome, tab_title};
use crate::window::layout::Rect;
use crate::window::place_at::PlaceAt;
use theme::layout::{sidebar, toolbar};

pub const RAIL_HOST: &str = "sidebar-rail";
pub const FAVICON: f32 = 16.0;
pub const DIVIDER: f32 = 1.0;

pub const GROUP_BAR_WIDTH: f32 = 2.0;
pub const GROUP_BAR_REACH: f32 = 3.5;
pub const GROUP_BAR_GAP: f32 = space::XXS;

pub const SPLIT_MAP_INSET: f32 = space::NONE;
pub const SPLIT_MAP_GAP: f32 = space::NONE;
pub const SPLIT_FAVICON_ROOM: f32 = space::XXS;
pub const SPLIT_FAVICON: f32 = 12.0;

#[derive(Clone, Debug)]
pub enum RailEntry {
    Tab(Arc<Tab>),
    Split {
        split: Arc<SplitView>,
        tabs: Vec<Arc<Tab>>,
    },
    Group {
        group: Arc<TabGroup>,
        children: Vec<Entry>,
        members: Vec<RailEntry>,
    },
}

impl RailEntry {
    pub fn tabs(&self) -> Vec<Arc<Tab>> {
        match self {
            RailEntry::Tab(tab) => vec![Arc::clone(tab)],
            RailEntry::Split { tabs, .. } => tabs.clone(),
            RailEntry::Group { members, .. } => members.iter().flat_map(RailEntry::tabs).collect(),
        }
    }

    fn holds(&self, tab: &Tab) -> bool {
        self.tabs().iter().any(|member| member.id == tab.id)
    }
}

#[derive(Clone, Debug, Default)]
pub struct RailTabs {
    pub tiles: Vec<Arc<Tab>>,
    pub pinned: Vec<RailEntry>,
    pub unpinned: Vec<RailEntry>,
}

impl RailTabs {
    pub fn of(sections: &Sections) -> Self {
        RailTabs {
            tiles: sections.tiles.clone(),
            pinned: flatten(&sections.pinned),
            unpinned: flatten(&sections.unpinned),
        }
    }

    #[cfg(test)]
    pub fn ids(&self) -> Vec<String> {
        self.tiles
            .iter()
            .cloned()
            .chain(self.pinned.iter().flat_map(RailEntry::tabs))
            .chain(self.unpinned.iter().flat_map(RailEntry::tabs))
            .map(|tab| tab.id.as_str().to_owned())
            .collect()
    }
}

fn flatten(entries: &[Entry]) -> Vec<RailEntry> {
    entries.iter().map(rail_entry).collect()
}

fn rail_entry(entry: &Entry) -> RailEntry {
    match entry {
        Entry::Tab { tab, .. } => RailEntry::Tab(Arc::clone(tab)),
        Entry::Split { split, tabs, .. } => RailEntry::Split {
            split: Arc::clone(split),
            tabs: tabs.clone(),
        },
        Entry::Group {
            group, children, ..
        } => RailEntry::Group {
            group: Arc::clone(group),
            children: children.clone(),
            members: flatten(children),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailRhythm {
    pub top: f32,
    pub row: f32,
    pub gap: f32,
    pub divider: Option<f32>,
    pub divider_lift: f32,
}

impl RailRhythm {
    pub fn dash_top(&self, height: f32) -> f32 {
        (height - DIVIDER) / 2.0 - self.divider_lift
    }
}

pub fn rail_rhythm(c: &Chrome, rect: Rect, tabs: &RailTabs) -> RailRhythm {
    let profile = &c.window.profile_id;
    let pinned_rows = !(tabs.tiles.is_empty() && tabs.pinned.is_empty());
    let shows_divider = !tabs.pinned.is_empty()
        || !c.sections.pinned.is_empty()
        || crate::sidebar::live_folders::has_folders(c, profile)
        || crate::sidebar::clear_divider::divider_actions_visible(c);
    let divider_lift = if pinned_rows {
        0.0
    } else {
        crate::sidebar::empty_divider_align(c, profile)
    };
    RailRhythm {
        top: c.layout.rail_tabs_top() - rect.y,
        row: sidebar::row_height(),
        gap: sidebar::row_gap(),
        divider: shows_divider.then(|| c.look.text_size.clear_divider_height()),
        divider_lift,
    }
}

fn shown_pinned(c: &Chrome, pinned: Vec<RailEntry>) -> Vec<RailEntry> {
    if !crate::sidebar::clear_divider::pinned_collapsed(c, &c.window.profile_id) {
        return pinned;
    }
    pinned
        .into_iter()
        .filter(|entry| c.active.is_some_and(|active| entry.holds(active)))
        .collect()
}

pub fn rail(c: &Chrome, rect: Rect) -> AnyElement {
    let mut tabs = RailTabs::of(c.sections);
    tabs.pinned = shown_pinned(c, std::mem::take(&mut tabs.pinned));
    let rhythm = rail_rhythm(c, rect, &tabs);
    let divider = rhythm.divider.map(|height| {
        div()
            .flex_none()
            .relative()
            .h(px(height - rhythm.divider_lift))
            .w_full()
            .child(
                div()
                    .absolute()
                    .top(px(rhythm.dash_top(height)))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(px(row_width(rect)))
                            .h(px(DIVIDER))
                            .overflow_hidden()
                            .child(crate::sidebar::clear_divider::dashes(c.p.divider)),
                    ),
            )
            .into_any_element()
    });
    let column = |rows: Vec<AnyElement>| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(rhythm.gap))
            .children(rows)
    };
    let above: Vec<AnyElement> = tabs
        .tiles
        .iter()
        .map(|tab| tab_button(c, tab, true, [rhythm.row, rhythm.row]))
        .chain(
            tabs.pinned
                .iter()
                .map(|entry| entry_button(c, entry, [row_width(rect), rhythm.row], 0)),
        )
        .collect();
    let mut new_tab = crate::sidebar::new_tab_shown().then(|| new_tab_button(c, rhythm.row));
    let mut below: Vec<AnyElement> = Vec::new();
    if crate::sidebar::new_tab_at_top(c) {
        below.extend(new_tab.take());
    }
    below.extend(
        tabs.unpinned
            .iter()
            .map(|entry| entry_button(c, entry, [row_width(rect), rhythm.row], 0)),
    );
    below.extend(new_tab);
    div()
        .id(RAIL_HOST)
        .debug_selector(|| RAIL_HOST.into())
        .place_at(rect)
        .on_mouse_down(MouseButton::Left, {
            let emit = c.emit.clone();
            move |_, window, cx| emit.send(Msg::RailPressed, window, cx)
        })
        .flex()
        .flex_col()
        .pt(px(rhythm.top))
        .children(sidebar_button(c, rect))
        .child(
            div()
                .id("sidebar-rail-tabs")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .pb(px(c.layout.frame.inset.max(space::S)))
                .flex()
                .flex_col()
                .items_center()
                .when(!above.is_empty(), |this| this.child(column(above)))
                .children(divider)
                .child(column(below)),
        )
        .into_any_element()
}

pub fn row_width(rect: Rect) -> f32 {
    rect.w - 2.0 * theme::layout::SIDEBAR_RAIL_TILE_INSET
}

fn entry_button(c: &Chrome, entry: &RailEntry, size: [f32; 2], depth: usize) -> AnyElement {
    match entry {
        RailEntry::Tab(tab) => tab_button(c, tab, false, size),
        RailEntry::Split { split, tabs } => split_button(c, split, tabs, size),
        RailEntry::Group {
            group,
            children,
            members,
        } => group_column(c, group, children, members, size, depth),
    }
}

pub fn group_member_tops(heights: &[f32], first_is_group: bool) -> Vec<f32> {
    let gap = sidebar::row_gap();
    let mut top =
        sidebar::GROUP_BORDER + sidebar::row_height() + if first_is_group { gap } else { 0.0 };
    heights
        .iter()
        .map(|height| {
            let at = top;
            top += height + gap;
            at
        })
        .collect()
}

fn group_column(
    c: &Chrome,
    group: &Arc<TabGroup>,
    children: &[Entry],
    members: &[RailEntry],
    [width, row]: [f32; 2],
    depth: usize,
) -> AnyElement {
    let window = c.window.id.as_str();
    let source = Entry::Group {
        group: Arc::clone(group),
        depth: 0,
        count: children.len(),
        children: children.to_vec(),
    };
    let height = entry_height(c.state, window, &source);
    let folded = FoldedRows::new(c.state, window, group);
    let shown: Vec<(&RailEntry, f32)> = if group.collapsed {
        kept_members(&folded, children, members)
            .into_iter()
            .map(|entry| (entry, row))
            .collect()
    } else {
        members
            .iter()
            .zip(children)
            .map(|(entry, child)| (entry, entry_height(c.state, window, child)))
            .collect()
    };
    let first_is_group = !group.collapsed && matches!(children.first(), Some(Entry::Group { .. }));
    let heights: Vec<f32> = shown.iter().map(|(_, height)| *height).collect();
    let tops = group_member_tops(&heights, first_is_group);
    let title = SharedString::from(crate::sidebar::group_list::label_of(c, group));
    let toggle = Msg::Store(Action::UpdateGroup {
        group: group.id.clone(),
        patch: GroupPatch {
            collapsed: Some(!group.collapsed),
            ..GroupPatch::default()
        },
    });
    let header_id = SharedString::from(format!("sidebar-rail-group-{}", group.id.as_str()));
    let header = TabControl::interactive(
        TabControl::icon(header_id, title.clone(), row)
            .w(px(width))
            .rounded(px(crate::sidebar::row_look::chrome_radius())),
        c.p,
    )
    .absolute()
    .left_0()
    .top(px(sidebar::GROUP_BORDER))
    .debug_selector(|| "sidebar-rail-group".into())
    .tooltip(tooltip_raw(title, c.p))
    .on_click(c.emit.click(toggle))
    .child(crate::sidebar::group_list::folder_or_icon(
        c,
        group.id.as_str(),
        group.icon.as_deref(),
        group.color,
        !group.collapsed,
    ));
    let bar = group_bar(group_bar_ink(c, group.color)).left(px(group_bar_left(depth)));
    let rows = shown.into_iter().zip(tops).map(|((entry, _), top)| {
        div().absolute().left_0().top(px(top)).child(entry_button(
            c,
            entry,
            [width, row],
            depth + 1,
        ))
    });
    div()
        .id(SharedString::from(format!(
            "sidebar-rail-group-column-{}",
            group.id.as_str()
        )))
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .child(bar)
        .child(header)
        .children(rows)
        .into_any_element()
}

fn kept_members<'a>(
    folded: &FoldedRows,
    children: &[Entry],
    members: &'a [RailEntry],
) -> Vec<&'a RailEntry> {
    let mut out = Vec::new();
    for (child, member) in children.iter().zip(members) {
        match (child, member) {
            (
                Entry::Group { children, .. },
                RailEntry::Group {
                    members: nested, ..
                },
            ) => out.extend(kept_members(folded, children, nested)),
            _ if folded.keeps(child) => out.push(member),
            _ => {}
        }
    }
    out
}

pub fn group_bar_left(depth: usize) -> f32 {
    -GROUP_BAR_REACH + depth as f32 * (GROUP_BAR_WIDTH + GROUP_BAR_GAP)
}

pub(crate) fn group_bar(ink: gpui::Hsla) -> gpui::Div {
    let inset = sidebar::GROUP_BORDER + space::XS;
    div()
        .absolute()
        .left(px(group_bar_left(0)))
        .top(px(inset))
        .bottom(px(inset))
        .w(px(GROUP_BAR_WIDTH))
        .rounded(px(GROUP_BAR_WIDTH / 2.0))
        .bg(ink)
}

pub(crate) fn group_bar_ink(c: &Chrome, color: Option<GroupColor>) -> gpui::Hsla {
    let theme = &c.look.theme;
    let palette = crate::sidebar::group_list::folder_art::cached_palette(
        crate::sidebar::group_list::group_tint(color),
        c.look.dark,
        theme.power_up_hue(),
        c.state.settings.folder_style,
        &theme.window_tint,
    );
    crate::primitives::theme_bridge::hsla(palette.stroke)
}

pub fn split_map(split: &SplitView, [width, height]: [f32; 2]) -> Vec<(state::TabId, Rect)> {
    let inner = [
        (width - 2.0 * SPLIT_MAP_INSET).max(0.0),
        (height - 2.0 * SPLIT_MAP_INSET).max(0.0),
    ];
    let evened = SplitView {
        slots: split
            .slots
            .iter()
            .map(|slot| evened_slot(slot, 1.0 / split.slots.len().max(1) as f64))
            .collect::<Vec<_>>(),
        ..split.clone()
    };
    crate::content::split_view::pane_rects(&evened, inner[0], inner[1], SPLIT_MAP_GAP)
        .into_iter()
        .map(|(tab, cell)| {
            let cell = Rect::new(
                cell.x + SPLIT_MAP_INSET,
                cell.y + SPLIT_MAP_INSET,
                cell.w,
                cell.h,
            );
            (tab, cell)
        })
        .collect()
}

fn evened_slot(slot: &SplitSlot, size: f64) -> SplitSlot {
    match slot {
        SplitSlot::Pane { tab_id, .. } => SplitSlot::Pane {
            size,
            tab_id: tab_id.clone(),
        },
        SplitSlot::Stack { stack, .. } => SplitSlot::Stack {
            size,
            stack: stack.clone(),
            stack_sizes: [0.5, 0.5],
        },
    }
}

fn split_button(
    c: &Chrome,
    split: &Arc<SplitView>,
    tabs: &[Arc<Tab>],
    [width, height]: [f32; 2],
) -> AnyElement {
    let row_active = tabs.iter().any(|tab| c.is_active(&tab.id));
    let outer = crate::sidebar::row_look::chrome_radius();
    let corner = radius::control().min(theme::tokens::concentric(outer, SPLIT_MAP_INSET));
    let map = split_map(split, [width, height]);
    let size = split_favicon_size(&map);
    let cells = map.into_iter().filter_map(|(id, cell)| {
        let tab = tabs.iter().find(|tab| tab.id == id)?;
        let title = tab_title(tab);
        let cell_id = SharedString::from(format!("sidebar-rail-split-pane-{}", tab.id.as_str()));
        let button = TabControl::action(cell_id, title.clone(), cell.h, corner)
            .absolute()
            .left(px(cell.x))
            .top(px(cell.y))
            .w(px(cell.w))
            .justify_center();
        Some(
            TabControl::interactive(button, c.p)
                .debug_selector(|| "sidebar-rail-split-pane".into())
                .tooltip(tooltip_raw(title, c.p))
                .on_mouse_down(MouseButton::Right, tab_row::menu(c, tab))
                .on_click(c.emit.click(Msg::Store(Action::ActivateTab {
                    tab: tab.id.clone(),
                })))
                .child(render_favicon(&c.favicon(tab), size, c.p))
                .into_any_element(),
        )
    });
    let id = SharedString::from(format!("sidebar-rail-split-{}", split.id.as_str()));
    let row = div()
        .id(id)
        .debug_selector(|| "sidebar-rail-split".into())
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded(px(outer));
    TabControl::backing(row, row_active.then_some(c.p.tab_selected))
        .children(cells)
        .into_any_element()
}

pub fn split_favicon_size(cells: &[(state::TabId, Rect)]) -> f32 {
    cells
        .iter()
        .map(|(_, cell)| split_favicon(*cell))
        .fold(SPLIT_FAVICON, f32::min)
        .floor()
}

pub fn split_favicon(cell: Rect) -> f32 {
    SPLIT_FAVICON
        .min(cell.w - SPLIT_FAVICON_ROOM)
        .min(cell.h - SPLIT_FAVICON_ROOM)
        .max(0.0)
}

fn tab_button(c: &Chrome, tab: &Arc<Tab>, tile: bool, [width, height]: [f32; 2]) -> AnyElement {
    let favicon = if tile {
        c.tile_favicon(tab)
    } else {
        c.favicon(tab)
    };
    let selected = c.active.is_some_and(|active| active.id == tab.id);
    let title = tab_title(tab);
    let id = SharedString::from(format!("sidebar-rail-tab-{}", tab.id.as_str()));
    let button = TabControl::icon(id, title.clone(), height)
        .w(px(width))
        .rounded(px(if tile {
            radius::control()
        } else {
            crate::sidebar::row_look::chrome_radius()
        }));
    let hover = if selected {
        c.p.tab_selected
    } else {
        c.p.tab_hover
    };
    let button = TabControl::interactive_with(button, hover, c.p);
    TabControl::backing(button, selected.then_some(c.p.tab_selected))
        .debug_selector(|| "sidebar-rail-tab".into())
        .tooltip(tooltip_raw(title, c.p))
        .on_mouse_down(MouseButton::Right, tab_row::menu(c, tab))
        .on_click(c.emit.click(Msg::Store(Action::ActivateTab {
            tab: tab.id.clone(),
        })))
        .child(render_favicon(&favicon, FAVICON, c.p))
        .into_any_element()
}

fn sidebar_button(c: &Chrome, rect: Rect) -> Option<AnyElement> {
    if !c.state.settings.show_sidebar_button || c.layout.top_bar() {
        return None;
    }
    let row = toolbar::row(c.state.settings.compact_toolbar);
    let tip = with_shortcut("Show Tabs", hint(c.state, "toggleSidebar"));
    Some(
        div()
            .absolute()
            .left(px((rect.w - row.button) / 2.0))
            .top(px(c.layout.card.y - rect.y + row.center - row.button / 2.0))
            .child(
                IconButton::new(
                    "sidebar-rail-toggle",
                    tabs_toggle_icon(c.state, c.window.id.as_str()),
                    c.p,
                )
                .square(row.button, row.button_radius)
                .glyph(toolbar::GLYPH)
                .fills(c.p.tab_hover, c.p.tab_pressed)
                .observed_control(crate::press_telemetry::dead_click::SIDEBAR_TOGGLE)
                .tooltip(tip, c.p)
                .on_click(c.emit.click(Msg::command("toggleSidebar"))),
            )
            .into_any_element(),
    )
}

fn new_tab_button(c: &Chrome, size: f32) -> AnyElement {
    IconButton::new("sidebar-rail-new-tab", Icon::Plus, c.p)
        .square(size, radius::control())
        .fills(c.p.tab_hover, c.p.tab_pressed)
        .observed_control(crate::press_telemetry::dead_click::NEW_TAB)
        .tooltip(with_shortcut("New Tab", hint(c.state, "newTab")), c.p)
        .on_click(c.emit.click(Msg::command("newTab")))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::RailRhythm;
    use crate::window::layout::Rect;
    use state::model::Orientation;
    use state::splits::{SplitSlot, SplitView, even_slots};
    use state::{SplitId, TabId, WindowId};

    #[test]
    fn a_split_shows_as_one_rail_row_with_its_panes_where_they_sit() {
        let split = SplitView::new(
            SplitId::new("s"),
            WindowId::new("w"),
            Orientation::Horizontal,
            even_slots(&[TabId::new("a"), TabId::new("b")]),
        );
        let cells = super::split_map(&split, [34.0, 30.0]);
        assert_eq!(cells.len(), 2);
        let (left, right) = (cells[0].1, cells[1].1);
        assert_eq!((left.x, left.y), (0.0, 0.0));
        assert_eq!(left.h, 30.0);
        assert_eq!(right.y, left.y);
        assert!((right.x - left.right()).abs() < 0.01);
        assert!(right.right() <= 34.0 + 0.01);
        assert_eq!(super::split_favicon(left), 12.0);
        let stacked = Rect::new(0.0, 0.0, 14.0, 12.0);
        assert_eq!(super::split_favicon(stacked), 10.0);
    }

    #[test]
    fn rail_split_favicons_keep_one_size_however_the_panes_are_resized() {
        let mut split = SplitView::new(
            SplitId::new("s"),
            WindowId::new("w"),
            Orientation::Horizontal,
            even_slots(&[TabId::new("a"), TabId::new("b"), TabId::new("c")]),
        );
        for (slot, size) in split.slots.iter_mut().zip([0.1, 0.15, 0.75]) {
            if let SplitSlot::Pane { size: share, .. } = slot {
                *share = size;
            }
        }
        let cells = super::split_map(&split, [34.0, 30.0]);
        assert_eq!(cells.len(), 3);
        let widths: Vec<f32> = cells.iter().map(|(_, cell)| cell.w).collect();
        assert!(
            widths.iter().all(|w| (w - widths[0]).abs() < 0.01),
            "{widths:?}"
        );
        assert_eq!(super::split_favicon_size(&cells), 9.0);
    }

    #[test]
    fn nested_group_bars_step_inward_without_overlapping() {
        let outer = super::group_bar_left(0);
        let inner = super::group_bar_left(1);
        assert!(inner >= outer + super::GROUP_BAR_WIDTH);
        assert!(super::group_bar_left(2) + super::GROUP_BAR_WIDTH < super::SPLIT_FAVICON);
    }

    #[test]
    fn the_rail_dash_sits_where_the_lifted_sidebar_dash_sits() {
        let rhythm = RailRhythm {
            top: 0.0,
            row: 30.0,
            gap: 2.0,
            divider: Some(21.0),
            divider_lift: 5.0,
        };
        let sidebar_dash_from_slot_start = (21.0 - super::DIVIDER) / 2.0 - 5.0;
        assert_eq!(rhythm.dash_top(21.0), sidebar_dash_from_slot_start);
    }
}
