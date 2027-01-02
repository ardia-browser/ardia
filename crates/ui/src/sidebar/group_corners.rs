use crate::sidebar::row_look::{action_radius, chrome_radius};
use theme::layout::sidebar;

pub(crate) fn group_radius() -> f32 {
    let row = chrome_radius().min(theme::tokens::capsule(sidebar::row_height()));
    if row > 0.0 {
        row + sidebar::GROUP_INSET
    } else {
        0.0
    }
}

pub(crate) fn group_inner_radius() -> f32 {
    theme::tokens::concentric(group_radius(), sidebar::GROUP_BORDER)
        .min(theme::tokens::capsule(sidebar::row_height()))
}

pub(crate) fn continuous_fits(radius: f32, height: f32) -> bool {
    radius * gpui::BorderStyle::CONTINUOUS_EXTENT <= height / 2.0
}

pub(super) fn group_action_radius() -> f32 {
    action_radius(group_inner_radius(), sidebar::row_height())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::row_look::{CLOSE_BOX, close_inset, sync_chrome_radius};

    #[test]
    fn group_actions_follow_the_header_even_with_square_tab_corners() {
        for minimal in [false, true] {
            sync_chrome_radius(Some(0.0), minimal);
            for size in theme::SidebarTextSize::all() {
                sidebar::set_row_metrics(sidebar::RowMetrics::of(minimal, size));
                assert_eq!(
                    group_action_radius(),
                    theme::tokens::icon_button::nested_radius(
                        group_inner_radius(),
                        close_inset(),
                        CLOSE_BOX,
                    ),
                    "{minimal} {size:?}",
                );
            }
        }
        sidebar::set_row_metrics(sidebar::RowMetrics::BASE);
        sync_chrome_radius(None, false);
    }

    #[test]
    fn group_corners_wrap_the_tab_corners_at_every_text_size() {
        for size in theme::SidebarTextSize::all() {
            sidebar::set_row_metrics(sidebar::RowMetrics::of(false, size));
            let midpoint = sidebar::row_height() / 2.0;
            for chosen in [None, Some(4.0), Some(10.0), Some(20.0)] {
                sync_chrome_radius(chosen, false);
                let row = chrome_radius().min(midpoint);
                assert_eq!(group_radius(), row + sidebar::GROUP_INSET);
                assert_eq!(
                    group_inner_radius(),
                    (group_radius() - sidebar::GROUP_BORDER).min(midpoint)
                );
            }
            sync_chrome_radius(Some(0.0), false);
            assert_eq!(group_radius(), 0.0);
            assert_eq!(group_inner_radius(), 0.0);
        }
        sidebar::set_row_metrics(sidebar::RowMetrics::BASE);
        sync_chrome_radius(None, false);
    }
}
