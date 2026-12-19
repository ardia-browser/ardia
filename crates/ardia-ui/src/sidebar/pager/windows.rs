use std::time::Instant;

use ardia_state::ProfileId;

use super::{PAGERS, Pager, Phase, REST, with_pager};

pub fn gesture_phase(event: &gpui::ScrollEvent, window: &str) -> Option<Phase> {
    use gpui::{ScrollDelta, ScrollPhase, TouchPhase};
    match event.gesture_phase {
        ScrollPhase::MayBegin => Some(Phase::Prepare),
        ScrollPhase::Began => Some(Phase::Started),
        ScrollPhase::Changed | ScrollPhase::Stationary => Some(Phase::Moved),
        ScrollPhase::Ended => Some(Phase::Ended),
        ScrollPhase::Cancelled => Some(Phase::Cancelled),
        ScrollPhase::None => match (event.delta, event.touch_phase) {
            (ScrollDelta::Pixels(_), TouchPhase::Started) => Some(Phase::Started),
            (ScrollDelta::Pixels(_), TouchPhase::Ended) => Some(Phase::Ended),
            (ScrollDelta::Pixels(_), TouchPhase::Cancelled) => Some(Phase::Cancelled),
            (ScrollDelta::Pixels(_), TouchPhase::Moved)
                if with_pager(window, |pager| pager.tracking()) =>
            {
                Some(Phase::Moved)
            }
            _ => None,
        },
    }
}

pub fn tint_between(order: &[ProfileId], position: f32) -> Option<(ProfileId, ProfileId, f32)> {
    let last = order.len().checked_sub(1)?;
    let at = position.clamp(0.0, last as f32);
    let below = at.floor();
    let fraction = at - below;
    let lower = below as usize;
    let page = |index: usize| order.get(index.min(last)).cloned();
    if fraction < REST {
        let only = page(lower)?;
        Some((only.clone(), only, 0.0))
    } else if fraction > 1.0 - REST {
        let only = page(lower + 1)?;
        Some((only.clone(), only, 0.0))
    } else {
        Some((page(lower)?, page(lower + 1)?, fraction))
    }
}

pub fn paging(window: &str) -> bool {
    PAGERS.with(|pagers| pagers.borrow().get(window).is_some_and(Pager::moving))
}

pub fn settling(window: &str) -> bool {
    PAGERS.with(|pagers| pagers.borrow().get(window).is_some_and(Pager::animating))
}

pub fn active(window: &str) -> bool {
    PAGERS.with(|pagers| {
        pagers
            .borrow()
            .get(window)
            .is_some_and(|pager| pager.moving() || pager.engaged())
    })
}

pub fn pager_position(window: &str, now: Instant) -> Option<f32> {
    PAGERS.with(|pagers| {
        pagers
            .borrow_mut()
            .get_mut(window)
            .filter(|pager| pager.moving())
            .map(|pager| pager.shown(now).page)
    })
}

pub fn library_lead(window: &str, now: Instant) -> f32 {
    PAGERS.with(|pagers| {
        pagers
            .borrow_mut()
            .get_mut(window)
            .map_or(0.0, |pager| pager.shown(now).lead)
    })
}

pub fn library_heading(window: &str) -> bool {
    PAGERS.with(|pagers| {
        pagers
            .borrow()
            .get(window)
            .is_some_and(Pager::heading_leading)
    })
}

pub fn close_every_library() -> usize {
    PAGERS.with(|pagers| {
        pagers
            .borrow_mut()
            .values_mut()
            .filter(|pager| pager.has_lead() || pager.heading_leading())
            .map(Pager::close_now)
            .count()
    })
}
