use super::{
    Chrome, CommandPanel, DROPDOWN_LIST_X, LIST_X, Variant, list_below, list_height, list_room,
    row_height, row_pitch, suggestion_row,
};
use crate::chrome_slots::{self, SlotId};
use crate::primitives::a11y::Role;
use crate::scale::px;
use gpui::{AnyElement, div, prelude::*};

pub(super) fn suggestion_list(
    c: &Chrome,
    panel: &CommandPanel,
    variant: Variant,
) -> Option<AnyElement> {
    let look = crate::omnibox::motion::look().map(|look| look.list);
    if !panel.list_shown() && look.as_ref().is_none_or(|l| l.height <= 0.0) {
        return None;
    }
    let dropdown = variant == Variant::Dropdown;
    let selected = panel.selected_index();
    let trailing = panel.tab_scope_hint();
    let live = crate::omnibox::motion::live();
    let shown = panel.result.items.len();
    let window = c.window.id.as_str();
    let custom = chrome_slots::shown_in(SlotId::OmniboxResultRow, window)
        || chrome_slots::inspection::inspecting(SlotId::OmniboxResultRow);
    let rows_in = look.as_ref().and_then(|l| l.rows_in);
    let height = look.as_ref().map_or_else(
        || list_height(c, variant, shown).min(list_room(c, variant)),
        |look| look.height,
    );
    if live && (panel.scroll.bounds().size.height - px(height)).abs() > gpui::px(0.01) {
        panel.scroll.scroll_to_item(selected);
    }
    let row_height = row_height(c, variant);
    let pitch = row_pitch(c, variant);
    let texts = crate::omnibox::labels::row_texts(&panel.result.items);
    let slot = |row: AnyElement| div().flex_none().h(px(pitch)).child(row);
    let list = div()
        .id("command-suggestions")
        .debug_selector(|| "command-suggestions-viewport".into())
        .role(Role::ListBox)
        .flex()
        .flex_col()
        .flex_none()
        .h(px(height))
        .overflow_hidden()
        .when(live, |this| this.overflow_y_scroll())
        .track_scroll(&panel.scroll)
        .px(px(if dropdown { DROPDOWN_LIST_X } else { LIST_X }))
        .pb(px(list_below(variant)))
        .children(panel.result.items.iter().enumerate().map(|(index, s)| {
            let row = suggestion_row(
                c,
                index,
                (s, texts[index].clone()),
                row_height,
                index == selected,
                (index == 0).then(|| trailing.clone()).flatten(),
                live,
            );
            let row = if custom {
                chrome_slots::compose(
                    SlotId::OmniboxResultRow,
                    window,
                    Some(&index.to_string()),
                    || row,
                )
            } else {
                row
            };
            match rows_in {
                Some((from, alpha)) if index >= from => slot(row).opacity(alpha),
                _ => slot(row),
            }
        }))
        .when_some(look.as_ref(), |this, look| {
            let leaving = crate::omnibox::labels::row_texts(&look.rows_out);
            let rows = look.rows_out.iter().zip(leaving);
            this.children(rows.enumerate().map(|(at, (s, text))| {
                slot(suggestion_row(
                    c,
                    shown + at,
                    (s, text),
                    row_height,
                    false,
                    None,
                    false,
                ))
                .opacity(look.out_alpha)
            }))
        });
    Some(list.into_any_element())
}
