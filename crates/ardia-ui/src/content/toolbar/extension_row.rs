use super::{Bar, ToolbarAction, action_button, ink_for, sidebar_field_row};
use crate::content::toolbar_extensions::{
    ExtensionDrag, drag_released, feed_from_host, grid_drag_ended, grid_shift,
};
use crate::msg::Msg;
use crate::scale::px;
use crate::window::chrome::Chrome;
use ardia_state::WindowId;
use ardia_theme::tokens::space;
use gpui::{AnyElement, Bounds, MouseButton, Pixels, div, prelude::*};

const CELL_HEIGHT: f32 = 26.0;
const CELL_MIN_WIDTH: f32 = 26.0;
const CELL_GAP: f32 = space::XXS;
const ROW_TO_TILES: f32 = space::S;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtensionGrid {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f32,
}

impl ExtensionGrid {
    pub fn fitting(count: usize, width: f32) -> Option<Self> {
        if count == 0 || width < CELL_MIN_WIDTH {
            return None;
        }
        let most = ((width + CELL_GAP) / (CELL_MIN_WIDTH + CELL_GAP)).floor() as usize;
        let columns = count.min(most.max(1));
        Some(Self {
            columns,
            rows: count.div_ceil(columns),
            cell_width: (width - (columns - 1) as f32 * CELL_GAP) / columns as f32,
        })
    }

    pub fn height(self) -> f32 {
        self.rows as f32 * (CELL_HEIGHT + CELL_GAP) - CELL_GAP + ROW_TO_TILES
    }

    fn pitch(self) -> (f32, f32) {
        (self.cell_width + CELL_GAP, CELL_HEIGHT + CELL_GAP)
    }
}

#[derive(Clone, Copy)]
pub(super) struct ActionCell {
    pub(super) size: (f32, f32),
    pitch: (f32, f32),
    columns: usize,
}

impl ActionCell {
    pub(super) fn shift(self, window: &WindowId, index: usize, count: usize) -> (f32, f32) {
        grid_shift(window, index, self.columns, self.pitch, count)
    }

    pub(super) fn badge_inset(self, button: f32) -> (f32, f32) {
        ((self.size.0 - button) / 2.0, (self.size.1 - button) / 2.0)
    }
}

pub fn holds_extensions(c: &Chrome) -> bool {
    c.state.settings.sidebar_extension_row && c.layout.sidebar_field
}

fn with_actions<R>(c: &Chrome, read: impl FnOnce(&[ToolbarAction]) -> R) -> Option<R> {
    let tab = c.active.filter(|_| holds_extensions(c))?;
    let feed = feed_from_host(c.host.as_ref(), &c.window.id, Some(&tab.id));
    Some(read(feed.actions_of(&c.window.profile_id)))
}

pub fn height(c: &Chrome, width: f32) -> f32 {
    with_actions(c, |actions| ExtensionGrid::fitting(actions.len(), width))
        .flatten()
        .map_or(0.0, ExtensionGrid::height)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupPlace {
    Icon,
    UnderRow((f32, f32, f32, f32)),
    ClosedSidebar,
}

pub fn popup_place(c: &Chrome, extension: &str) -> PopupPlace {
    if !holds_extensions(c) {
        return PopupPlace::Icon;
    }
    let Some(sidebar) = c.layout.sidebar.or(c.layout.peek) else {
        return PopupPlace::ClosedSidebar;
    };
    if with_actions(c, |actions| actions.iter().any(|a| a.id == extension)).unwrap_or(false) {
        return PopupPlace::Icon;
    }
    let width = crate::sidebar::sidebar_inner_width(c);
    let bottom = sidebar.y + c.layout.first_row_top + height(c, width) - ROW_TO_TILES;
    PopupPlace::UnderRow((sidebar.x + (sidebar.w - width) / 2.0, bottom, width, 0.0))
}

pub fn switch_openings(c: &Chrome) -> Vec<Bounds<Pixels>> {
    let shown = c.layout.sidebar.is_some() || c.layout.peek.is_some();
    if !shown || c.ui.menu.is_some() || c.host.extension_popup(&c.window.id).is_none() {
        return Vec::new();
    }
    with_actions(c, |actions| {
        actions
            .iter()
            .filter_map(|action| crate::popovers::extensions::anchor_of(&c.window.id, &action.id))
            .collect()
    })
    .unwrap_or_default()
}

pub fn extension_row(c: &Chrome, width: f32) -> Option<AnyElement> {
    let tab = c.active?;
    with_actions(c, |actions| {
        let grid = ExtensionGrid::fitting(actions.len(), width)?;
        let row = sidebar_field_row();
        let bar = Bar {
            c,
            ink: ink_for(c, None),
            row: &row,
            pressed: Some("sidebar_extension_row_presses"),
        };
        let count = actions.len();
        let reorderable = !c.window.profile_id.is_incognito() && count > 1;
        let emit = c.emit.clone();
        Some(
            div()
                .id("sidebar-extension-row")
                .debug_selector(|| "sidebar-extension-row".into())
                .flex_none()
                .w(px(width))
                .h(px(grid.height()))
                .flex()
                .flex_col()
                .gap(px(CELL_GAP))
                .children(
                    actions
                        .chunks(grid.columns)
                        .enumerate()
                        .map(|(line, cells)| {
                            div()
                                .flex_none()
                                .w_full()
                                .flex()
                                .gap(px(CELL_GAP))
                                .children(cells.iter().enumerate().map(|(column, action)| {
                                    action_button(
                                        &bar,
                                        &tab.id,
                                        action,
                                        (line * grid.columns + column, count),
                                        reorderable,
                                        Some(ActionCell {
                                            size: (grid.cell_width, CELL_HEIGHT),
                                            pitch: grid.pitch(),
                                            columns: grid.columns,
                                        }),
                                    )
                                }))
                                .children(
                                    (cells.len()..grid.columns).map(|_| div().flex_1().min_w_0()),
                                )
                        }),
                )
                .on_drop(move |_: &ExtensionDrag, window, cx| {
                    drag_released(window);
                    if let Some((extension, to)) =
                        grid_drag_ended(grid.columns, grid.pitch(), count)
                    {
                        ardia_telemetry::counts::count("toolbar_extension_moves");
                        emit.send(Msg::MoveExtension { extension, to }, window, cx);
                    }
                    window.refresh();
                })
                .on_mouse_up_out(MouseButton::Left, |_, window, _| {
                    if crate::content::toolbar_extensions::drag_ended().is_some() {
                        window.refresh();
                    }
                })
                .into_any_element(),
        )
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_extensions_fill_one_row_and_more_wrap() {
        let few = ExtensionGrid::fitting(4, 233.0).unwrap();
        assert_eq!((few.columns, few.rows), (4, 1));
        assert!((few.cell_width * 4.0 + CELL_GAP * 3.0 - 233.0).abs() < 0.01);
        let many = ExtensionGrid::fitting(12, 233.0).unwrap();
        assert_eq!((many.columns, many.rows), (8, 2));
        assert_eq!(many.height() - few.height(), CELL_HEIGHT + CELL_GAP);
        assert_eq!(ExtensionGrid::fitting(0, 233.0), None);
    }
}
