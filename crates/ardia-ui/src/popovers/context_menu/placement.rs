use super::{MENU_MARGIN, MENU_WIDTH, SUBMENU_OVERLAP, panel};

pub(super) fn menu_width() -> f32 {
    if ardia_theme::dusk::enabled() {
        324.0
    } else {
        MENU_WIDTH
    }
}

pub(super) fn stacked_levels(lefts: &[f32]) -> Vec<bool> {
    let step = menu_width() - panel::ROW_INSET - SUBMENU_OVERLAP;
    lefts
        .iter()
        .enumerate()
        .map(|(depth, left)| {
            let parent = if depth == 0 { 0.0 } else { lefts[depth - 1] };
            (left - parent).abs() < step - 0.5
        })
        .collect()
}

pub(super) fn submenu_lefts(anchor_x: f32, viewport: f32, scale: f32, depths: usize) -> Vec<f32> {
    let width = menu_width() * scale;
    let margin = MENU_MARGIN * scale;
    let lo = margin;
    let hi = (viewport - margin - width).max(lo);
    let root_left = anchor_x.clamp(lo, hi);
    let step = (menu_width() - panel::ROW_INSET - SUBMENU_OVERLAP) * scale;
    let fits = |left: f32| left >= lo && left <= hi;
    let mut parent = root_left;
    let mut leftward: Option<bool> = None;
    let mut lefts = Vec::with_capacity(depths);
    for _ in 0..depths {
        let going_left = *leftward.get_or_insert_with(|| {
            if fits(parent + step) {
                false
            } else if fits(parent - step) {
                true
            } else {
                parent - lo > hi - parent
            }
        });
        let left = if going_left {
            (parent - step).clamp(lo, parent.max(lo))
        } else {
            (parent + step).clamp(parent.min(hi), hi)
        };
        parent = left;
        lefts.push((left - root_left) / scale);
    }
    lefts
}
