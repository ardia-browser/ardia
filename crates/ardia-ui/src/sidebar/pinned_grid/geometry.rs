use ardia_state::settings::{Settings, TopAppsLayout};
use ardia_theme::layout::sidebar;

use crate::window::chrome::Chrome;

pub const MIN_TILE: f32 = 50.0;
pub const BALANCED_MAX_COLUMNS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridShape {
    Spread,
    Balanced,
    Rows,
}

impl GridShape {
    pub fn of(settings: &Settings) -> Self {
        match settings.top_apps_layout {
            TopAppsLayout::Rows => Self::Rows,
            TopAppsLayout::Tiles if settings.balanced_top_apps => Self::Balanced,
            TopAppsLayout::Tiles => Self::Spread,
        }
    }
}

pub fn pin_grid(count: usize, inner_width: f32, shape: GridShape) -> (usize, f32) {
    if shape == GridShape::Rows {
        return (1, inner_width.max(0.0));
    }
    let gap = sidebar::PINNED_TILE_GAP;
    let fit = (((inner_width + gap) / (MIN_TILE + gap)).floor() as usize).max(1);
    let count = count.max(1);
    let columns = if shape == GridShape::Balanced {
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
    pub rows: bool,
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

pub fn fitted_grid(
    count: usize,
    inner_width: f32,
    shape: GridShape,
    scale: DeviceScale,
) -> GridFit {
    let (columns, width) = pin_grid(count, inner_width, shape);
    let rows = shape == GridShape::Rows;
    let gap = sidebar::PINNED_TILE_GAP;
    let height = sidebar::pinned_tile_height();
    if !scale.usable() {
        return GridFit {
            rows,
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
        rows,
        columns,
        width: scale.points_of(scale.drawn_pixels(width).min(fitting)),
        gap: scale.points_of(gap_pixels),
        height: scale.points_of(scale.drawn_pixels(height)),
    }
}
