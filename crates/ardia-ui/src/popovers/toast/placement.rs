use ardia_state::windows::Toast;
use ardia_theme::layout::panel;

use super::{has_two_buttons, toast_layout, toast_motion};
use crate::window::layout::{ChromeLayout, Rect};

pub(crate) struct Placement {
    pub page: Rect,
    pub top: f32,
    pub lean_left: f32,
    pub lean_right: f32,
}

pub(crate) fn stack(layout: &ChromeLayout, page: Rect, shown: &[&Toast]) -> Placement {
    let page = layout.clear_of_peek(page);
    let widest = shown
        .iter()
        .map(|toast| crate::primitives::toasts::toast_width(Some(page.w), has_two_buttons(toast)))
        .fold(0.0, f32::max);
    let (lean_left, lean_right) = crate::window::overlay_stage::centring_insets(
        layout,
        page.x,
        page.right(),
        widest + 2.0 * toast_layout::EDGE,
    );
    let edge = crate::window::caption_buttons::page_top_clear_of_corner(
        layout,
        page.x + lean_left + (page.w - lean_left - lean_right - widest) / 2.0,
        widest,
        page.y,
    );
    let gap = if edge > page.y {
        panel::POPOVER_MARGIN
            .max(toast_motion::ARRIVE_DROP)
            .max(toast_motion::LEAVE_RISE)
    } else {
        panel::POPOVER_MARGIN
    };
    Placement {
        page,
        top: edge + gap,
        lean_left,
        lean_right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::toasts::toast_width;
    use crate::window::layout::{LayoutInput, chrome_layout, floating_for_tests};
    use ardia_state::model::EffectiveLayout;

    fn busy_tab() -> Toast {
        let action = format!("{}42", super::super::BUSY_TAB_ACTION);
        let kind = ardia_state::windows::ToastKind::Info;
        super::super::toast("A tab is busy", kind, Some(&action), 0)
    }

    fn widest_card(layout: &ChromeLayout) -> Rect {
        let toast = busy_tab();
        assert!(has_two_buttons(&toast));
        let placed = stack(layout, layout.page(), &[&toast]);
        let page = placed.page;
        let width = toast_width(Some(page.w), true);
        let room = page.w - placed.lean_left - placed.lean_right;
        let left = page.x + placed.lean_left + (room - width) / 2.0;
        Rect::new(left, placed.top, width, toast_layout::CAPSULE_HEIGHT)
    }

    #[test]
    fn a_floating_sidebar_never_has_a_toast_over_its_window_buttons() {
        for layout in [EffectiveLayout::ArcSidebar, EffectiveLayout::Sidebar] {
            for trailing in [false, true] {
                for width in [500.0, 640.0, 760.0, 1000.0, 1360.0] {
                    for step in 0..=20 {
                        let peek = step as f32 / 20.0;
                        let laid = chrome_layout(LayoutInput {
                            width,
                            trailing,
                            peek,
                            ..LayoutInput::for_tests(layout)
                        });
                        let card = widest_card(&laid);
                        let case = format!("{layout:?} {trailing} {width} {peek}: {card:?}");
                        assert!(card.w > 0.0, "{case}");
                        let Some(sidebar) = laid.peek else {
                            continue;
                        };
                        assert!(
                            card.right() <= sidebar.x || card.x >= sidebar.right(),
                            "{case} covers {sidebar:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_floating_sidebar_with_room_beside_it_leaves_toasts_at_the_window_centre() {
        for trailing in [false, true] {
            let layout = floating_for_tests(trailing, 1.0);
            let card = widest_card(&layout);
            assert!((card.x + card.w / 2.0 - layout.width / 2.0).abs() < 0.01);
        }
    }
}
