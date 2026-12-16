use super::*;
use crate::sidebar::drag_motion::{TabDropZone, TabDropZones};
use crate::sidebar::strip_drag::StripTabDrop;
use crate::sidebar::tab_row::{tab_drop_folder, tab_drop_split};

pub(super) fn strip_tab_drop_preview(
    c: &Chrome,
    target: &Tab,
    width: f32,
    drop: &StripTabDrop,
    active: bool,
) -> gpui::Div {
    let open = drop.zone == Some(TabDropZone::Group);
    let half = match drop.zone {
        Some(TabDropZone::Split(half)) => Some(half),
        _ => None,
    };
    let panes = half.is_some() || drop.panel.is_some();
    let dragged = strip_drag::local_dragged(&c.window.id);
    div()
        .debug_selector(|| "strip-tab-drop-preview".into())
        .relative()
        .w(px(width))
        .h(px(ITEM_HEIGHT))
        .rounded(px(tab_radius()))
        .when(drop.panel.is_some(), |d| d.bg(c.p.panel))
        .when(panes && !active && drop.panel.is_none(), |d| {
            d.bg(c.p.tab_hover)
        })
        .flex()
        .items_center()
        .pl(px(CHIP_PAD_LEFT))
        .pr(px(CHIP_PAD_RIGHT))
        .gap(px(CHIP_LABEL_GAP))
        .child(tab_drop_folder(c, target, open))
        .when(panes, |d| {
            d.child(tab_drop_split(
                c,
                target,
                dragged.as_ref(),
                half,
                TabDropZones::for_strip(width),
                ITEM_HEIGHT,
                strip_drag::tab_drop_split_slide(&c.window.id),
            ))
        })
        .when(!panes, |d| {
            d.child(div().flex_1().min_w_0().child(fade_label(
                tab_title(target),
                c.p.text_tab,
                c.points(type_size::small()),
            )))
        })
}

pub(super) fn compact_tab_drop_preview(c: &Chrome) -> Option<AnyElement> {
    let drop = strip_drag::tab_drop_preview(&c.window.id)?;
    let bounds = drop.panel?;
    let target = c.state.tab(drop.tab.as_str())?;
    let emit = c.emit.clone();
    let window = c.window.id.clone();
    let preview = strip_tab_drop_preview(c, target, bounds.w, &drop, false)
        .id("strip-compact-drop-target")
        .debug_selector(|| "strip-compact-drop-target".into())
        .occlude()
        .on_drop(move |_: &TabDrag, w, cx| {
            local_commit(&window, &emit, w, cx);
        });
    Some(
        gpui::deferred(
            gpui::anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(bounds.x), px(bounds.y)))
                .child(preview),
        )
        .with_priority(2)
        .into_any_element(),
    )
}
