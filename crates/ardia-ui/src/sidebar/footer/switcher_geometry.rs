use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitcherLevels {
    pub selected: f32,
    pub hovered: f32,
    pub idle: f32,
}

impl SwitcherLevels {
    pub fn of(self, selected: bool) -> f32 {
        if selected { self.selected } else { self.idle }
    }

    pub fn at(self, distance: f32, rest: f32) -> f32 {
        let near = (1.0 - distance.abs()).clamp(0.0, 1.0);
        rest + (self.selected - rest) * near
    }
}

pub fn switcher_levels(icon: bool) -> SwitcherLevels {
    if icon {
        SwitcherLevels {
            selected: 1.0,
            hovered: 0.7,
            idle: 0.42,
        }
    } else {
        SwitcherLevels {
            selected: sidebar::SWITCHER_ALPHA_SELECTED,
            hovered: sidebar::SWITCHER_ALPHA_HOVERED,
            idle: sidebar::SWITCHER_ALPHA_REST,
        }
    }
}

pub fn switcher_cell(icon: bool) -> f32 {
    if icon {
        SWITCHER_ICON_CELL
    } else {
        sidebar::SWITCHER_ITEM
    }
}

pub fn switcher_band_top() -> f32 {
    (sidebar::FOOTER_HEIGHT - FOOTER_BOTTOM_GAP - sidebar::SWITCHER_BAND_HEIGHT) / 2.0
}

pub fn on_pixel_grid(width: f32, pixel: f32) -> f32 {
    (width / pixel).ceil() * pixel
}

pub fn switcher_icons(
    icons: Vec<Option<String>>,
    active: Option<usize>,
    room: f32,
    pixel: f32,
) -> Vec<Option<String>> {
    let fits = |marks: &[Option<String>]| -> bool {
        marks
            .iter()
            .map(|i| on_pixel_grid(switcher_cell(i.is_some()), pixel))
            .sum::<f32>()
            <= room
    };
    if fits(&icons) {
        return icons;
    }
    let only_active: Vec<Option<String>> = icons
        .into_iter()
        .enumerate()
        .map(|(index, icon)| if Some(index) == active { icon } else { None })
        .collect();
    if fits(&only_active) {
        only_active
    } else {
        only_active.iter().map(|_| None).collect()
    }
}

pub fn dots_row_room(width: f32, side_room: f32) -> f32 {
    if side_room > sidebar::inset() {
        width - side_room
    } else {
        width - 2.0 * sidebar::inset()
    }
}

pub fn fitted_cells(icons: &[Option<String>], room: f32, pixel: f32) -> Option<Vec<f32>> {
    let natural: Vec<f32> = icons
        .iter()
        .map(|i| on_pixel_grid(switcher_cell(i.is_some()), pixel))
        .collect();
    if natural.iter().sum::<f32>() <= room || icons.iter().any(Option::is_some) {
        return Some(natural);
    }
    let share = room.max(0.0) / icons.len() as f32;
    let cell = (share / pixel).floor() * pixel;
    (cell >= SQUEEZED_CELL_MIN).then(|| vec![cell; icons.len()])
}

pub fn within_row(widths: &[f32], index: usize, offset: f32) -> f32 {
    let start: f32 = widths.iter().take(index).sum();
    let end: f32 = widths.iter().sum::<f32>() - widths.get(index).copied().unwrap_or(0.0);
    offset.clamp(-start, (end - start).max(-start))
}

pub fn dot_size(cell: f32) -> f32 {
    sidebar::SWITCHER_DOT
        .min(cell - SQUEEZED_DOT_GAP)
        .max(cell / 2.0)
}

pub fn dots_row_left_inset(width: f32, row: f32, side_room: f32) -> f32 {
    (row + 2.0 * side_room - width).clamp(0.0, side_room.max(0.0))
}
