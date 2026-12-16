use super::*;
use crate::sidebar::drag_motion::tab_drop::TabDropZones;
use crate::sidebar::strip_layout::{ITEM_HEIGHT, ITEM_TOP, TITLE_MIN_CHIP, TITLED_CHIP};

#[derive(Clone, Debug, PartialEq)]
pub struct LocalDrop {
    pub tab: TabId,
    pub from: Option<usize>,
    pub from_split: Vec<TabId>,
    pub spot: StripSpot,
    pub slots: Vec<StripSlot>,
    pub spatial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::sidebar) struct StripTabDrop {
    pub tab: TabId,
    pub zone: Option<TabDropZone>,
    pub panel: Option<ScreenRect>,
}

impl StripTabDrop {
    pub(super) fn spot(&self) -> Option<StripSpot> {
        Some(match self.zone? {
            TabDropZone::Group => StripSpot::Group(self.tab.clone()),
            TabDropZone::Split(half) => StripSpot::Split(self.tab.clone(), half),
        })
    }
}

pub(super) fn ordinary_source(drag: &LocalDrag) -> bool {
    let at = drag.from.or_else(|| {
        drag.slots.iter().position(|slot| {
            matches!(slot.kind, SlotKind::Split { .. }) && slot.tabs.contains(&drag.tab)
        })
    });
    at.and_then(|i| drag.slots.get(i))
        .is_some_and(|slot| slot.ordinary)
}

fn strip_zone(bounds: ScreenRect, pointer: (f32, f32)) -> Option<TabDropZone> {
    use crate::scale::px;
    TabDropZones::for_strip(bounds.w).at(gpui::point(
        px(pointer.0 - bounds.x),
        px(pointer.1 - bounds.y),
    ))
}

pub(super) fn tab_drop_at(
    drag: &LocalDrag,
    pointer: (f32, f32),
    now: Instant,
) -> Option<StripTabDrop> {
    if !ordinary_source(drag) || !drag.viewport.contains(&pointer.0) {
        return None;
    }
    if let Some(previous) = &drag.tab_drop
        && let Some(panel) = previous.panel.filter(|panel| panel.contains(pointer))
    {
        return Some(StripTabDrop {
            tab: previous.tab.clone(),
            zone: strip_zone(panel, pointer),
            panel: Some(panel),
        });
    }
    let top = drag.strip_bottom - STRIP_HEIGHT + ITEM_TOP;
    if pointer.1 < top || pointer.1 >= drag.strip_bottom {
        return None;
    }
    drag.slots.iter().enumerate().find_map(|(i, slot)| {
        let SlotKind::Tab(tab) = &slot.kind else {
            return None;
        };
        if !slot.ordinary || Some(i) == drag.from {
            return None;
        }
        let left = drag.origin_x + slot.left + drag.shifts[i].value(now);
        if pointer.0 < left + GAP || pointer.0 >= left + slot.width - GAP {
            return None;
        }
        let bounds = ScreenRect {
            x: left,
            y: top,
            w: slot.width,
            h: ITEM_HEIGHT,
        };
        if slot.width >= TITLE_MIN_CHIP {
            return Some(StripTabDrop {
                tab: tab.clone(),
                zone: Some(strip_zone(bounds, pointer)?),
                panel: None,
            });
        }
        let width = (TITLED_CHIP + ardia_theme::tokens::space::XXXL * 2.0)
            .min(drag.viewport.end - drag.viewport.start);
        let panel = ScreenRect {
            x: (left + (slot.width - width) / 2.0).clamp(
                drag.viewport.start,
                (drag.viewport.end - width).max(drag.viewport.start),
            ),
            y: drag.strip_bottom,
            w: width,
            h: ITEM_HEIGHT,
        };
        Some(StripTabDrop {
            tab: tab.clone(),
            zone: None,
            panel: Some(panel),
        })
    })
}

pub(in crate::sidebar) fn tab_drop_preview(window: &WindowId) -> Option<StripTabDrop> {
    with(|c| c.locals.get(window)?.tab_drop.clone())
}

pub(in crate::sidebar) fn inline_tab_drop(window: &WindowId, tab: &TabId) -> Option<StripTabDrop> {
    with(|c| {
        let drop = c.locals.get(window)?.tab_drop.as_ref()?;
        (&drop.tab == tab && drop.panel.is_none()).then(|| drop.clone())
    })
}

pub(in crate::sidebar) fn tab_drop_split_slide(window: &WindowId) -> Option<Slide> {
    with(|c| c.locals.get(window)?.tab_drop_dwell.split_slide())
}

pub fn local_dragged(window: &WindowId) -> Option<TabId> {
    with(|c| c.locals.get(window).map(|d| d.tab.clone()))
}

pub fn local_hidden_slot(window: &WindowId) -> Option<usize> {
    with(|c| {
        let drag = c.locals.get(window)?;
        (!drag.lifted).then_some(drag.from).flatten()
    })
}

pub fn cancel_local(window: &WindowId) {
    with(|c| {
        c.locals.remove(window);
    });
}

pub fn take_local_drop(
    window: &WindowId,
    now: Instant,
    release: Option<(f32, f32)>,
) -> Option<LocalDrop> {
    with(|c| {
        let mut drag = c.locals.remove(window)?;
        if let Some(at) = release.filter(|_| drag.tab_drop.is_some()) {
            update_local(&mut drag, at, now);
        }
        if drag.lifted {
            return None;
        }
        let spot = drag.spot?;
        let ghost = drag.pointer.0 - drag.grab - drag.origin_x;
        let offsets = drag
            .slots
            .iter()
            .enumerate()
            .filter(|(i, _)| drag.from_split.len() < 2 || Some(*i) != drag.from)
            .map(|(i, slot)| match drag.from {
                Some(from) if from == i => (slot.key.clone(), ghost - slot.left),
                _ => (slot.key.clone(), drag.shifts[i].value(now)),
            })
            .collect();
        c.landed.insert(window.clone(), LandedMotion { offsets });
        Some(LocalDrop {
            tab: drag.tab,
            from: drag.from,
            from_split: drag.from_split,
            spot,
            slots: drag.slots,
            spatial: drag.tab_drop.is_some(),
        })
    })
}
