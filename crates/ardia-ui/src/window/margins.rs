use gpui::{AnyElement, InteractiveElement, IntoElement, MouseButton, Styled, div, px};

use crate::window::layout::{ChromeLayout, Rect};

pub fn margin_rects(layout: &ChromeLayout) -> Vec<Rect> {
    let card = layout.card;
    if card.w <= 0.0 || card.h <= 0.0 {
        return Vec::new();
    }
    let mut left = 0.0_f32;
    let mut right = layout.width;
    for taken in [layout.sidebar, layout.resize].into_iter().flatten() {
        if taken.x + taken.w / 2.0 < card.x + card.w / 2.0 {
            left = left.max(taken.right());
        } else {
            right = right.min(taken.x);
        }
    }
    let top = layout
        .strip
        .map_or(0.0, |strip| strip.bottom().clamp(0.0, card.y));
    [
        Rect::new(left, top, right - left, card.y - top),
        Rect::new(
            left,
            card.bottom(),
            right - left,
            layout.height - card.bottom(),
        ),
        Rect::new(left, card.y, card.x - left, card.h),
        Rect::new(card.right(), card.y, right - card.right(), card.h),
    ]
    .into_iter()
    .filter(|rect| rect.w > 0.0 && rect.h > 0.0)
    .collect()
}

pub fn margin_drag_regions(layout: &ChromeLayout) -> Vec<AnyElement> {
    margin_rects(layout)
        .into_iter()
        .enumerate()
        .map(|(index, rect)| {
            crate::sidebar::header::window_drag(div())
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count < 2 && !window.is_fullscreen() {
                        ardia_telemetry::counts::count("window_margin_drags");
                    }
                })
                .id(("window-margin", index))
                .debug_selector(|| "window-margin".into())
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.w))
                .h(px(rect.h))
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::layout::{LayoutInput, chrome_layout};
    use ardia_state::model::EffectiveLayout;

    fn input(layout: EffectiveLayout, inset: f32, dock: f32, trailing: bool) -> LayoutInput {
        LayoutInput {
            width: 1100.0,
            height: 700.0,
            layout,
            inset,
            sidebar_width: 240.0,
            trailing,
            dock,
            peek: 0.0,
            compact: false,
            full_screen: false,
            page_full_screen: false,
            has_sidebar: true,
            field_hidden: false,
        }
    }

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn a_hidden_sidebar_leaves_four_margins_around_the_card() {
        let layout = chrome_layout(input(EffectiveLayout::ArcSidebar, 9.0, 0.0, false));
        let margins = margin_rects(&layout);
        assert_eq!(margins.len(), 4, "{margins:?}");
        assert!(margins.iter().any(|rect| rect.contains(500.0, 4.0)));
        assert!(margins.iter().any(|rect| rect.contains(4.0, 300.0)));
        assert!(margins.iter().any(|rect| rect.contains(1096.0, 300.0)));
        assert!(margins.iter().any(|rect| rect.contains(500.0, 696.0)));
        assert!(margins.iter().all(|rect| !overlaps(*rect, layout.card)));
    }

    #[test]
    fn margins_keep_off_a_docked_sidebar_and_its_resize_handle_on_either_side() {
        for trailing in [false, true] {
            let layout = chrome_layout(input(EffectiveLayout::Sidebar, 9.0, 1.0, trailing));
            let sidebar = layout.sidebar.expect("a docked sidebar");
            let resize = layout.resize.expect("a resize handle");
            let margins = margin_rects(&layout);
            assert!(!margins.is_empty(), "{trailing}");
            for rect in &margins {
                assert!(!overlaps(*rect, sidebar), "{trailing} {rect:?} {sidebar:?}");
                assert!(!overlaps(*rect, resize), "{trailing} {rect:?} {resize:?}");
                assert!(!overlaps(*rect, layout.card), "{trailing} {rect:?}");
            }
        }
    }

    #[test]
    fn a_shown_tab_strip_keeps_its_band_and_a_hidden_one_leaves_the_top_margin() {
        let shown = chrome_layout(input(EffectiveLayout::TopStrip, 9.0, 1.0, false));
        let strip = shown.strip.expect("the strip shows");
        assert!(
            margin_rects(&shown)
                .iter()
                .all(|rect| !overlaps(*rect, strip) && rect.y >= strip.bottom()),
            "{shown:?}"
        );
        let mut hidden_input = input(EffectiveLayout::TopStrip, 9.0, 1.0, false);
        hidden_input.has_sidebar = false;
        let hidden = chrome_layout(hidden_input);
        assert_eq!(hidden.strip, None, "{hidden:?}");
        assert!(
            margin_rects(&hidden)
                .iter()
                .any(|rect| rect.contains(500.0, 4.0)),
            "{hidden:?}"
        );
    }

    #[test]
    fn a_frameless_card_has_no_margins() {
        let layout = chrome_layout(input(EffectiveLayout::ArcSidebar, 0.0, 0.0, false));
        assert!(margin_rects(&layout).is_empty(), "{layout:?}");
    }
}
