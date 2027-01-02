use std::time::{Duration, Instant};

use super::{SETTLE_RESPONSE, SwipePager};

impl SwipePager {
    pub(crate) fn profile_landing(&self) -> Option<Instant> {
        const REMAINING_PAGES: f32 = 0.015;
        let settle = self.settle?;
        let end = settle.start + Duration::from_secs_f32(SETTLE_RESPONSE);
        let frame = Duration::from_secs_f32(1.0 / 120.0);
        let mut at = settle.start;
        while at < end {
            let (position, _) = self.motion.sample(settle, at);
            if (position - settle.to).abs() <= REMAINING_PAGES {
                return Some((at + frame).min(end));
            }
            at += frame;
        }
        Some(end)
    }
}
