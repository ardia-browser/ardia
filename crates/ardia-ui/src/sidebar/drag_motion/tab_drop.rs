use std::time::{Duration, Instant};

use ardia_state::TabId;
use ardia_theme::layout::sidebar;
use gpui::{Bounds, Pixels, Point, Size, point, size};

use crate::scale::px;
use crate::sidebar::drag::SplitHalf;

use super::{ROOM_OMEGA, Slide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sidebar) enum TabDropZone {
    Group,
    Split(SplitHalf),
}

pub(crate) const TAB_DROP_DWELL_MS: u64 = 100;

#[derive(Clone, Debug, Default)]
pub(in crate::sidebar) struct TabDropDwell {
    target: Option<(TabId, Instant)>,
    split: Option<Slide>,
}

impl TabDropDwell {
    pub(in crate::sidebar) fn aim(
        &mut self,
        target: &TabId,
        now: Instant,
    ) -> (bool, Option<Duration>) {
        let dwell = Duration::from_millis(TAB_DROP_DWELL_MS);
        if let Some((old, since)) = &self.target
            && old == target
        {
            return (now.saturating_duration_since(*since) >= dwell, None);
        }
        self.target = Some((target.clone(), now));
        self.split = None;
        (false, Some(dwell + Duration::from_millis(5)))
    }

    pub(in crate::sidebar) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(in crate::sidebar) fn aiming(&self) -> bool {
        self.target.is_some()
    }

    pub(in crate::sidebar) fn aim_split(
        &mut self,
        half: Option<SplitHalf>,
        now: Instant,
        still: bool,
    ) {
        self.split = half.map(|half| {
            let to_left = if half == SplitHalf::Left { 1.0 } else { 0.0 };
            let mut slide = self
                .split
                .filter(|_| !still)
                .unwrap_or_else(|| Slide::resting(to_left, ROOM_OMEGA));
            slide.aim(to_left, now);
            slide
        });
    }

    pub(in crate::sidebar) fn split_slide(&self) -> Option<Slide> {
        self.split
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::sidebar) struct TabDropZones {
    band: Bounds<Pixels>,
    group_end: Pixels,
    split_at: Pixels,
}

impl TabDropZones {
    pub(in crate::sidebar) fn new(row: Size<Pixels>, icon_width: f32) -> Self {
        let band = Bounds::new(
            point(gpui::px(0.0), row.height / 4.0),
            size(row.width, row.height / 2.0),
        );
        let group_end =
            px(sidebar::ROW_CONTENT_LEFT + icon_width + crate::sidebar::tab_row::TITLE_GAP / 2.0);
        Self::from_band(band, group_end)
    }

    pub(in crate::sidebar) fn for_strip(width: f32) -> Self {
        use crate::sidebar::strip_layout::{
            CHIP_LABEL_GAP, CHIP_PAD_LEFT, FAVICON, GAP, ITEM_HEIGHT,
        };
        let band = Bounds::new(
            point(px(GAP), Pixels::ZERO),
            size(px(width - GAP * 2.0), px(ITEM_HEIGHT)),
        );
        Self::from_band(band, px(CHIP_PAD_LEFT + FAVICON + CHIP_LABEL_GAP / 2.0))
    }

    fn from_band(band: Bounds<Pixels>, group_end: Pixels) -> Self {
        let group_end = group_end.min(band.center().x);
        Self {
            band,
            group_end,
            split_at: (group_end + band.right()) / 2.0,
        }
    }

    pub(in crate::sidebar) fn at(self, pointer: Point<Pixels>) -> Option<TabDropZone> {
        self.band.contains(&pointer).then(|| {
            if pointer.x < self.group_end {
                TabDropZone::Group
            } else if pointer.x < self.split_at {
                TabDropZone::Split(SplitHalf::Left)
            } else {
                TabDropZone::Split(SplitHalf::Right)
            }
        })
    }

    pub(in crate::sidebar) fn bounds(self, zone: TabDropZone) -> Bounds<Pixels> {
        let (left, right) = match zone {
            TabDropZone::Group => (self.band.left(), self.group_end),
            TabDropZone::Split(SplitHalf::Left) => (self.group_end, self.split_at),
            TabDropZone::Split(SplitHalf::Right) => (self.split_at, self.band.right()),
        };
        Bounds::new(
            point(left, self.band.top()),
            size(right - left, self.band.size.height),
        )
    }
}
