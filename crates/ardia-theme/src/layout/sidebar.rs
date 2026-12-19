pub const HEADER: f32 = 46.0;
pub const INSET: f32 = super::CARD_INSET;
pub const PINNED_TOP: f32 = 54.0;
pub const PINNED_TILE_HEIGHT: f32 = 41.0;
pub const PINNED_TILE_GAP: f32 = 6.0;
pub const ROW_RADIUS: f32 = 10.0;
pub const PINNED_TILE_RADIUS: f32 = ROW_RADIUS;
pub const PINNED_RESTING_HAIRLINE: f32 = 0.5;
pub const ROW_HEIGHT: f32 = 34.0;
pub const ROW_GAP: f32 = 3.0;
pub const ROW_PITCH: f32 = ROW_HEIGHT + ROW_GAP;
pub const ROW_CONTENT_LEFT: f32 = 9.0;
pub const ROW_TRAILING: f32 = 6.0;
pub const ROW_FAVICON: f32 = 16.0;
pub const ROW_TITLE_GAP: f32 = 5.0;
pub const DIA_ROW_TITLE_GAP: f32 = 7.0;
pub const ROW_SELECTED_HAIRLINE: f32 = 0.5;
pub const GROUP_INDENT: f32 = 16.0;
pub const GROUP_BORDER: f32 = 0.5;
pub const GROUP_RADIUS: f32 = crate::tokens::radius::CARD;
pub const GROUP_INSET: f32 = 3.0;
pub const SCROLL_EDGE_LINE: f32 = 1.0;
pub const FOOTER_HEIGHT: f32 = 41.0;
pub const SWITCHER_BAND_HEIGHT: f32 = 28.0;
pub const SWITCHER_DOT: f32 = 6.0;
pub const SWITCHER_ITEM: f32 = 12.0;
pub const SWITCHER_ALPHA_SELECTED: f32 = 0.85;
pub const SWITCHER_ALPHA_HOVERED: f32 = 0.4;
pub const SWITCHER_ALPHA_REST: f32 = 0.2;
pub const PROFILE_NAME_MIN_TRUNCATED: f32 = 52.0;
pub const SPINNER_SIZE: f32 = 12.0;

pub const FIELD_HEIGHT: f32 = 34.0;
pub const TAB_TITLE_GAP: f32 = 7.0;
pub const PINNED_FAVICON: f32 = 16.0;

fn tuned(metric: crate::theme_look::Metric, stock: f32) -> f32 {
    crate::theme_look::metric(metric).unwrap_or(stock)
}

pub fn inset() -> f32 {
    tuned(crate::theme_look::Metric::SidebarInset, INSET)
}

pub fn field_height() -> f32 {
    tuned(crate::theme_look::Metric::FieldHeight, FIELD_HEIGHT)
}

pub fn field_text_left_or(stock: f32) -> f32 {
    tuned(crate::theme_look::Metric::FieldTextLeft, stock)
}

pub fn field_gap_or(stock: f32) -> f32 {
    tuned(crate::theme_look::Metric::FieldGap, stock)
}

pub fn new_tab_glyph() -> Option<f32> {
    crate::theme_look::metric(crate::theme_look::Metric::NewTabGlyph)
}

pub fn new_tab_stroke_or(stock: f32) -> f32 {
    tuned(crate::theme_look::Metric::NewTabStroke, stock)
}

pub fn pinned_min_width_or(stock: f32) -> f32 {
    tuned(crate::theme_look::Metric::PinnedMinWidth, stock)
}

pub fn pinned_gap() -> f32 {
    tuned(crate::theme_look::Metric::PinnedGap, PINNED_TILE_GAP)
}

pub fn row_favicon() -> f32 {
    tuned(crate::theme_look::Metric::RowFavicon, ROW_FAVICON)
}

pub fn row_title_gap() -> f32 {
    tuned(crate::theme_look::Metric::RowTitleGap, TAB_TITLE_GAP)
}

pub fn pinned_favicon() -> f32 {
    tuned(crate::theme_look::Metric::PinnedFavicon, PINNED_FAVICON)
}

pub const MINIMALISM_ROW_HEIGHT: f32 = 28.0;
pub const MINIMALISM_ROW_GAP: f32 = 2.0;
pub const MINIMALISM_PINNED_TILE_HEIGHT: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowMetrics {
    pub row_height: f32,
    pub row_gap: f32,
    pub pinned_height: f32,
}

impl RowMetrics {
    pub const BASE: RowMetrics = RowMetrics {
        row_height: ROW_HEIGHT,
        row_gap: ROW_GAP,
        pinned_height: PINNED_TILE_HEIGHT,
    };

    pub fn of(minimalism: bool, text_size: super::SidebarTextSize) -> RowMetrics {
        RowMetrics::of_with(crate::theme_look::themed_metrics(), minimalism, text_size)
    }

    pub fn of_with(
        themed: Option<crate::theme_look::LookMetrics>,
        minimalism: bool,
        text_size: super::SidebarTextSize,
    ) -> RowMetrics {
        let pick = |own: Option<f32>, stock: f32, minimal: f32| match own {
            Some(own) if (own - stock).abs() > f32::EPSILON => own,
            _ if minimalism => minimal,
            _ => stock,
        };
        let base = RowMetrics {
            row_height: pick(
                themed.map(|m| m.row_height),
                ROW_HEIGHT,
                MINIMALISM_ROW_HEIGHT,
            ),
            row_gap: pick(themed.map(|m| m.row_gap), ROW_GAP, MINIMALISM_ROW_GAP),
            pinned_height: pick(
                themed.map(|m| m.pinned_height),
                PINNED_TILE_HEIGHT,
                MINIMALISM_PINNED_TILE_HEIGHT,
            ),
        };
        let scale = text_size.scale();
        if scale == 1.0 {
            return base;
        }
        RowMetrics {
            row_height: (base.row_height * scale).round(),
            row_gap: (base.row_gap * scale).round(),
            pinned_height: (base.pinned_height * scale).round(),
        }
    }
}

thread_local! {
    static METRICS: std::cell::Cell<RowMetrics> = const { std::cell::Cell::new(RowMetrics::BASE) };
}

pub fn set_row_metrics(metrics: RowMetrics) -> bool {
    METRICS.with(|cell| cell.replace(metrics) != metrics)
}

pub fn row_metrics() -> RowMetrics {
    METRICS.with(std::cell::Cell::get)
}

pub fn row_height() -> f32 {
    row_metrics().row_height
}

pub fn row_gap() -> f32 {
    row_metrics().row_gap
}

pub fn row_pitch() -> f32 {
    let m = row_metrics();
    m.row_height + m.row_gap
}

pub fn pinned_tile_height() -> f32 {
    row_metrics().pinned_height
}

pub fn row_radius(height: f32) -> f32 {
    (height / 3.0).min(ROW_RADIUS)
}

pub fn header_of(address_bar_in_sidebar: bool, lights_y: f32) -> f32 {
    if address_bar_in_sidebar {
        HEADER
    } else {
        HEADER - (super::lights::CENTER[1] - lights_y)
    }
}

pub fn first_row_top(address_bar_in_sidebar: bool, lights_y: f32) -> f32 {
    header_of(address_bar_in_sidebar, lights_y) + (PINNED_TOP - HEADER)
}

pub fn row_top(index: usize, first_row_top: f32) -> f32 {
    first_row_top + index as f32 * ROW_PITCH
}
