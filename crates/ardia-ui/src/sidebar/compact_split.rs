use std::sync::Arc;

use ardia_state::TabId;
use ardia_state::splits::SplitView;
use ardia_state::tabs::Tab;
use ardia_theme::IconTheme;
use gpui::{AnyElement, IntoElement, MouseButton, ParentElement, Styled, div, prelude::*};

use crate::msg::{MenuTarget, Msg};
use crate::primitives::a11y::Accessible;
use crate::scale::px;
use crate::sidebar::drag::{self, DragKind, DropContext, Ghost};
use crate::sidebar::hover_card;
use crate::sidebar::pinned_grid::{
    TileState, TileStyle, icon_theme, selected_backdrop, selected_face, tile_face,
};
use crate::sidebar::tab_row::drag_payload;
use crate::sidebar::tab_row::row_id;
use crate::sidebar::{folders, member_icon, row_look};
use crate::window::chrome::Chrome;

const MAX_SIDE: f32 = 16.0;
const MIN_SIDE: f32 = 10.0;
const INSET: f32 = row_look::SPACE_XS;
const FILL: f32 = 0.78;

pub fn compact_layout(count: usize, width: f32) -> (Vec<usize>, f32) {
    let rows = match count {
        0 => vec![],
        1 | 2 => vec![count],
        _ => vec![2, count.min(folders::MOSAIC_MAX) - 2],
    };
    let columns = rows.iter().copied().max().unwrap_or(1) as f32;
    let column = ((width - 2.0 * INSET) / columns).max(0.0);
    let side = (column * FILL).clamp(MIN_SIDE, MAX_SIDE);
    let side = if rows.len() > 1 {
        side.min(folders::MOSAIC_CELL)
    } else {
        side
    };
    (rows, side)
}

pub fn split_label(c: &Chrome, members: &[Arc<Tab>]) -> String {
    let titles: Vec<String> = members
        .iter()
        .map(|tab| crate::sidebar::tab_row::shown_title(c, tab))
        .collect();
    format!("Split View: {}", titles.join(", "))
}

pub(crate) fn compact_split_tile(
    c: &Chrome,
    glass_group: u64,
    split: &Arc<SplitView>,
    members: &folders::FolderMembers,
    width: f32,
) -> AnyElement {
    let open = members.iter().any(|tab| c.is_active(&tab.id));
    let key = c.window.id.as_str().to_owned();
    let hover_key = format!("split:{}", split.id.as_str());
    let hovered = row_look::is_hovered(&key, &hover_key);
    let hover_redraw = crate::window::panes::redraw_part();
    let hover_window = key.clone();
    let lead = members.first().map(|tab| tab.id.clone());
    let selector = format!("compact-split:{}", split.id.as_str());
    let hairline = c.p.divider;
    let (rows, side) = compact_layout(members.len(), width);
    let mut rest = members.iter();
    let rows: Vec<AnyElement> = rows
        .into_iter()
        .map(|count| {
            let row: Vec<&Arc<Tab>> = rest.by_ref().take(count).collect();
            let last = row.len().saturating_sub(1);
            div()
                .flex()
                .flex_1()
                .items_center()
                .children(row.into_iter().enumerate().map(|(index, tab)| {
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(index < last, |this| {
                            this.border_r(px(1.)).border_color(hairline)
                        })
                        .debug_selector({
                            let id = tab.id.clone();
                            move || format!("compact-split-icon:{}", id.as_str())
                        })
                        .child(member_icon::member_icon(
                            c,
                            tab,
                            row_look::row_marks(c.state, tab),
                            side,
                        ))
                }))
                .into_any_element()
        })
        .collect();
    let style = TileStyle::of(c);
    let shown = members
        .iter()
        .find(|tab| c.is_active(&tab.id))
        .or(members.first());
    let theme = shown.map_or(IconTheme::Default, |tab| icon_theme(c, tab));
    let selection = (open && !style.quiet).then(|| selected_face(theme, c.look, style.mode));
    let backdrop = shown.and_then(|tab| {
        selected_backdrop(
            c.host.as_ref(),
            &c.tile_favicon(tab),
            selection,
            theme,
            c.look,
            style.mode,
            width,
        )
    });
    let mut face = tile_face(
        row_id("compact-split", split.id.as_str()),
        width,
        c.look,
        style,
        TileState {
            seat: None,
            active: open,
            selected: false,
            bare: false,
            hover: Some(hovered),
            selection,
            theme,
            glass_group,
            backdrop,
            transition: None,
        },
    )
    .relative()
    .a11y_button(split_label(c, members))
    .aria_selected(open)
    .debug_selector(move || selector)
    .when(drag::is_dragged(c, &members[0].id), |this| this.invisible())
    .on_hover(crate::sidebar::scroll_hold::held_hover(
        hover_window.clone(),
        format!("compact-split:{hover_key}"),
        move |hovered, window, cx| {
            row_look::set_hovered(
                &hover_window,
                &hover_key,
                *hovered,
                hover_redraw,
                window,
                cx,
            )
        },
    ));
    if let Some(first) = members.first() {
        let ids: Vec<TabId> = members.iter().map(|tab| tab.id.clone()).collect();
        let source = c.drag_source();
        let drops = DropContext::new(c);
        let press_key = key.clone();
        let drag_key = key;
        let lead_tab = Arc::clone(first);
        face = face
            .on_mouse_down(MouseButton::Left, move |event, _, _| {
                drag::note_press(&press_key, event.position)
            })
            .on_drag(drag_payload(c, first), move |_, grab, window, cx| {
                let props = source.snapshot();
                let c = props.chrome().ink();
                let mut ghost = Ghost::new(
                    &c,
                    &lead_tab,
                    DragKind::Tile,
                    drag::row_ghost_width(&c),
                    width,
                );
                ghost.count = ids.len();
                ghost.art = Some(crate::sidebar::split_rules::ghost_panes(&c, &ids));
                drag::begin(
                    &drag_key,
                    &lead_tab.id,
                    DragKind::Tile,
                    &drops,
                    grab,
                    &ghost,
                );
                drag::begin_tiles(&drag_key, ids.clone());
                hover_card::dismiss(&drag_key, window, cx);
                window.refresh();
                ghost.card = ghost.card.snapped(window);
                cx.new(|_| ghost.view())
            });
    }
    if let Some(lead) = lead {
        let pick_emit = c.emit.clone();
        let pick = lead.clone();
        let menu_emit = c.emit.clone();
        face = face
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if open {
                    return;
                }
                pick_emit.send(
                    Msg::PickTab {
                        tab: pick.clone(),
                        toggle: false,
                        range: false,
                    },
                    window,
                    cx,
                );
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                menu_emit.send(
                    Msg::Menu(Some((MenuTarget::Tab(lead.clone()), event.position))),
                    window,
                    cx,
                );
            });
    }
    face.child(
        div()
            .absolute()
            .inset_0()
            .px(px(INSET))
            .py(px(INSET))
            .flex()
            .flex_col()
            .children(rows),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_logos_share_a_row_and_a_third_sits_under_them() {
        assert_eq!(compact_layout(2, 53.0).0, vec![2]);
        assert_eq!(compact_layout(3, 53.0).0, vec![2, 1]);
        assert_eq!(compact_layout(4, 53.0).0, vec![2, 2]);
    }

    #[test]
    fn logos_shrink_only_as_far_as_their_rows_need() {
        let (_, two) = compact_layout(2, 53.0);
        let (_, three) = compact_layout(3, 53.0);
        assert_eq!(two, MAX_SIDE);
        assert!(three < two && three >= MIN_SIDE);
        assert_eq!(compact_layout(2, 20.0).1, MIN_SIDE);
        assert!(compact_layout(4, 200.0).1 <= folders::MOSAIC_CELL);
    }
}
