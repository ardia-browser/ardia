use super::*;
use crate::sidebar::strip_drag::FloatingTab;

pub(super) fn dragged_tab(c: &Chrome, floating_tab: &FloatingTab, left: f32) -> Option<AnyElement> {
    let tab = c.state.tab(floating_tab.tab.as_str())?;
    let width = floating_tab.width;
    let active = c.is_active(&tab.id);
    let surface = c.surface();
    let band = (active && !floating())
        .then(|| site_band(&surface, tab))
        .flatten();
    let ink = band.map_or(surface.p.tab_selected_text, |_| {
        crate::content::toolbar::ink_for(&surface, Some(tab)).text
    });
    let wash = row_look::container_mark(c.state, tab).filter(|_| !floating());
    let compact = chip_compact(active, width);
    let inset = compact.then(|| (width - FAVICON) / 2.0);
    let favicon = surface.favicon(tab);
    let lift = chip_favicon_lift(&surface, &favicon, true, band, wash);
    Some(
        div()
            .absolute()
            .left(px(left))
            .top_0()
            .w(px(width))
            .h(px(STRIP_HEIGHT))
            .debug_selector(|| "strip-dragged-tab".into())
            .when(floating_tab.is_armed, |this| this.opacity(opacity::STRONG))
            .child(selected_shape(&surface, width, band, wash))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(ITEM_TOP))
                    .h(px(ITEM_HEIGHT))
                    .pl(px(inset.unwrap_or(CHIP_PAD_LEFT)))
                    .pr(px(inset.unwrap_or(CHIP_PAD_RIGHT)))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_none()
                            .relative()
                            .children(row_look::favicon_chip(&lift, FAVICON))
                            .child(render_favicon(&favicon, FAVICON, surface.p)),
                    )
                    .when(!compact, |this| {
                        this.child(chip_title(tab_title(tab), ink, width))
                    }),
            )
            .into_any_element(),
    )
}
