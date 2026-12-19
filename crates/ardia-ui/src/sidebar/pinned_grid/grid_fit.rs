use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridRule {
    pub min_width: f32,
    pub balanced_rows: bool,
}

impl GridRule {
    pub const STOCK: GridRule = GridRule {
        min_width: MIN_TILE,
        balanced_rows: false,
    };

    pub fn themed() -> GridRule {
        GridRule {
            min_width: themed_min_width().unwrap_or(MIN_TILE),
            balanced_rows: themed_balanced_rows(),
        }
    }
}

fn themed_min_width() -> Option<f32> {
    Some(sidebar::pinned_min_width_or(MIN_TILE))
}

fn themed_balanced_rows() -> bool {
    ardia_theme::theme_look::layout_options().pinned_rows
        == ardia_theme::theme_look::PinnedRows::Balanced
}

pub fn pin_grid(count: usize, inner_width: f32, balanced: bool) -> (usize, f32) {
    pin_grid_with(count, inner_width, balanced, GridRule::themed())
}

pub fn pin_grid_with(
    count: usize,
    inner_width: f32,
    balanced: bool,
    rule: GridRule,
) -> (usize, f32) {
    let gap = sidebar::pinned_gap();
    let fit = (((inner_width + gap) / (rule.min_width + gap)).floor() as usize).max(1);
    let count = count.max(1);
    let columns = if balanced || rule.balanced_rows {
        let rows = count.div_ceil(BALANCED_MAX_COLUMNS.min(fit));
        count.div_ceil(rows)
    } else {
        count.min(fit)
    };
    let width = ((inner_width - gap * (columns as f32 - 1.0)) / columns as f32 * 2.0).floor() / 2.0;
    (columns, width.max(0.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceScale {
    pub interface: f32,
    pub backing: f32,
}

impl DeviceScale {
    pub fn of(c: &Chrome) -> Self {
        DeviceScale {
            interface: crate::scale::current(),
            backing: f32::from_bits(c.ui.scale_bits),
        }
    }

    pub fn bits(self) -> u64 {
        (u64::from(self.interface.to_bits()) << 32) | u64::from(self.backing.to_bits())
    }

    fn usable(self) -> bool {
        [self.interface, self.backing]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
    }

    pub fn drawn_pixels(self, points: f32) -> f32 {
        let pixels = points * self.interface * self.backing;
        (pixels.abs() - 0.5).ceil().copysign(pixels)
    }

    fn points_of(self, pixels: f32) -> f32 {
        pixels / self.backing / self.interface
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridFit {
    pub columns: usize,
    pub width: f32,
    pub gap: f32,
    pub height: f32,
}

impl GridFit {
    pub fn span(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns.max(1)) as f32;
        (rows * self.height + (rows - 1.0) * self.gap).max(0.0)
    }
}

pub fn fitted_grid(count: usize, inner_width: f32, balanced: bool, scale: DeviceScale) -> GridFit {
    let (columns, width) = pin_grid(count, inner_width, balanced);
    let gap = sidebar::pinned_gap();
    let height = sidebar::pinned_tile_height();
    if !scale.usable() {
        return GridFit {
            columns,
            width,
            gap,
            height,
        };
    }
    let gap_pixels = scale.drawn_pixels(gap);
    let room = scale.drawn_pixels(inner_width) - gap_pixels * (columns - 1) as f32;
    let fitting = (room / columns as f32).floor().max(0.0);
    GridFit {
        columns,
        width: scale.points_of(scale.drawn_pixels(width).min(fitting)),
        gap: scale.points_of(gap_pixels),
        height: scale.points_of(scale.drawn_pixels(height)),
    }
}
