use super::*;
use crate::sidebar::drag_motion::Slide;
use crate::sidebar::drag_motion::tab_drop::TabDropZones;

pub(in crate::sidebar) fn tab_drop_split(
    c: &Chrome,
    target: &Tab,
    dragged: Option<&TabId>,
    half: Option<drag::SplitHalf>,
    zones: TabDropZones,
    height: f32,
    slide: Option<Slide>,
) -> AnyElement {
    let dragged = dragged
        .and_then(|id| c.state.tab(id.as_str()))
        .map(Arc::as_ref);
    let tones = drag::split_pane_tones(c, c.is_active(&target.id));
    let now = motion_clock::now();
    let slide = slide.filter(|_| !motion_clock::still());
    let to_left = slide.map_or_else(
        || {
            if half == Some(drag::SplitHalf::Left) {
                1.0
            } else {
                0.0
            }
        },
        |slide| slide.value(now),
    );
    let left = zones.bounds(TabDropZone::Split(drag::SplitHalf::Left));
    let right = zones.bounds(TabDropZone::Split(drag::SplitHalf::Right));
    let gap = px(PANE_GAP);
    let place = |at: f32, pane: gpui::Div| {
        pane.absolute()
            .left(left.left() + (right.left() - left.left()) * at + gap / 2.0)
            .top(px(PANE_INSET))
            .w((left.size.width - gap).max(Pixels::ZERO))
            .flex_none()
    };
    let backdrop = |side, at| {
        let (fill, selector) = if half == Some(side) {
            (
                tones.hover,
                match side {
                    drag::SplitHalf::Left => "tab-drop-split-left",
                    drag::SplitHalf::Right => "tab-drop-split-right",
                },
            )
        } else {
            (tones.rest, "tab-drop-split-rest")
        };
        place(
            at,
            split_preview_shell(height)
                .bg(fill)
                .debug_selector(move || selector.into()),
        )
    };
    div()
        .absolute()
        .inset_0()
        .child(backdrop(drag::SplitHalf::Left, 0.0))
        .child(backdrop(drag::SplitHalf::Right, 1.0))
        .child(place(
            to_left,
            split_preview_pane(c, Some(target), c.p.text_tab, height)
                .debug_selector(|| "tab-drop-split-target".into()),
        ))
        .child(place(
            1.0 - to_left,
            split_preview_pane(c, dragged, c.p.text_tab, height)
                .debug_selector(|| "tab-drop-split-dragged".into()),
        ))
        .when(slide.is_some_and(|slide| slide.moving(now)), |d| {
            d.child(frame_pump())
        })
        .into_any_element()
}

pub(in crate::sidebar) fn tab_drop_folder(c: &Chrome, tab: &Tab, open: bool) -> AnyElement {
    div()
        .debug_selector(move || {
            if open {
                "tab-drop-folder-open".into()
            } else {
                "tab-drop-folder-closed".into()
            }
        })
        .size(px(row_look::icon_size(c)))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(crate::sidebar::group_list::sidebar_folder(
            row_id("tab-drop-folder", tab.id.as_str()),
            c.look,
            c.state.settings.folder_style,
            None,
            open,
        ))
        .into_any_element()
}

fn split_preview_shell(row_height: f32) -> gpui::Div {
    let corner = (row_look::chrome_radius() - PANE_INSET).max(0.0);
    let height = row_height - PANE_INSET * 2.0;
    div().flex_1().min_w_0().h(px(height)).rounded(px(corner))
}

fn split_preview_pane(
    c: &Chrome,
    tab: Option<&Tab>,
    ink: gpui::Hsla,
    row_height: f32,
) -> gpui::Div {
    split_preview_shell(row_height)
        .pl(px(space::S))
        .pr(px(space::XXS))
        .flex()
        .items_center()
        .gap(px(space::XS))
        .when_some(tab, |d, tab| {
            d.child(render_favicon(
                &c.favicon(tab),
                c.look.icon_points(14.),
                c.p,
            ))
            .child(fade_label(
                tab_title(tab),
                ink,
                c.points(type_size::small()),
            ))
        })
}

pub(super) fn split_preview(
    c: &Chrome,
    tab: &Tab,
    look: drag::PreviewLook,
    active: bool,
) -> AnyElement {
    let half = look.half;
    let (rest, empty) = drag::active_pane_tones(c);
    let height = sidebar::row_height();
    let pane = split_preview_pane(c, Some(tab), c.p.text_tab, height).bg(rest);
    let dragged = drag::live_drag(c.window.id.as_str());
    let dragged = dragged.as_ref().and_then(|id| c.state.tab(id.as_str()));
    let slot = split_preview_pane(c, dragged.map(Arc::as_ref), c.p.text_selected, height).bg(empty);
    let frame = div()
        .absolute()
        .inset_0()
        .rounded(px(row_look::chrome_radius()))
        .when(!active, |d| d.bg(c.p.tab_selected))
        .opacity(look.shown);
    let Some(width) = look.width else {
        let (first, second) = match half {
            drag::SplitHalf::Left => (slot.into_any_element(), pane.into_any_element()),
            drag::SplitHalf::Right => (pane.into_any_element(), slot.into_any_element()),
        };
        return frame
            .p(px(PANE_INSET))
            .flex()
            .gap(px(PANE_GAP))
            .child(first)
            .child(second)
            .into_any_element();
    };
    let inset = f32::from(px(PANE_INSET));
    let gap = f32::from(px(PANE_GAP));
    let slot_w = ((width - inset * 2.0 - gap) / 2.0).max(0.0);
    let pitch = slot_w + gap;
    let place = |x: f32, d: gpui::Div| {
        d.absolute()
            .top(px(PANE_INSET))
            .left(Pixels::from(inset + x))
            .w(Pixels::from(slot_w))
            .flex_none()
    };
    frame
        .child(place((1.0 - look.to_left) * pitch, slot))
        .child(place(look.to_left * pitch, pane))
        .into_any_element()
}
