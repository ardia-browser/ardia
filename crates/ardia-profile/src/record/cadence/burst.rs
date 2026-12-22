use super::{Demand, FrameActivity, rate};
use crate::FrameSlot;
use serde_json::{Map, Value};

const RECOVERY_FRAMES: u8 = 3;

#[derive(Clone, Copy, Default)]
struct BurstTotals {
    frames: u64,
    missed: u64,
    worst_gap_us: u64,
}

#[derive(Clone, Copy)]
pub(super) struct DropEvent {
    slot: FrameSlot,
    displayed: bool,
    activity: FrameActivity,
    pub(super) gap_us: u64,
    missed: u64,
    burst: BurstTotals,
    pub(super) frame: Demand,
}

#[derive(Clone, Copy)]
pub(super) struct Burst {
    pub(super) displayed: bool,
    activity: FrameActivity,
    gap_us: u64,
    missed: u64,
    totals: BurstTotals,
    recovery: u8,
    clean: u64,
    clean_worst_gap_us: u64,
    pub(super) frame: Demand,
}

impl Burst {
    pub(super) fn open(
        frame: Demand,
        activity: FrameActivity,
        displayed: bool,
        gap_us: u64,
        missed: u64,
    ) -> Self {
        Self {
            displayed,
            activity,
            gap_us,
            missed,
            totals: BurstTotals {
                frames: 1,
                missed,
                worst_gap_us: gap_us,
            },
            recovery: RECOVERY_FRAMES,
            clean: 0,
            clean_worst_gap_us: 0,
            frame,
        }
    }

    pub(super) fn extend(&mut self, gap_us: u64, missed: u64) {
        self.totals.frames += self.clean + 1;
        self.totals.missed += missed;
        self.totals.worst_gap_us = self
            .totals
            .worst_gap_us
            .max(self.clean_worst_gap_us)
            .max(gap_us);
        self.recovery = RECOVERY_FRAMES;
        self.clean = 0;
        self.clean_worst_gap_us = 0;
    }

    pub(super) fn settle(&mut self, gap_us: u64) -> bool {
        self.clean += 1;
        self.clean_worst_gap_us = self.clean_worst_gap_us.max(gap_us);
        self.recovery = self.recovery.saturating_sub(1);
        self.recovery == 0
    }

    pub(super) fn into_event(self, slot: FrameSlot) -> DropEvent {
        DropEvent {
            slot,
            displayed: self.displayed,
            activity: self.activity,
            gap_us: self.gap_us,
            missed: self.missed,
            burst: self.totals,
            frame: self.frame,
        }
    }
}

fn component(site: &std::panic::Location<'_>) -> &'static str {
    let file = site.file();
    let areas = [
        "sidebar",
        "window",
        "settings",
        "omnibox",
        "onboarding",
        "plugins",
        "primitives",
        "bookmarks_bar",
        "ntp",
        "media",
        "import",
        "alert",
        "little_search",
    ];
    let mut parts = file.rsplit(['/', '\\']);
    let leaf = parts.next().unwrap_or_default().trim_end_matches(".rs");
    if let Some(area) = areas.iter().find(|area| **area == leaf) {
        return area;
    }
    parts
        .find_map(|part| areas.iter().find(|area| **area == part).copied())
        .unwrap_or("ui")
}

impl DropEvent {
    pub(super) fn slow(slot: FrameSlot, frame: Demand, activity: FrameActivity) -> Self {
        Self {
            slot,
            displayed: false,
            activity,
            gap_us: 0,
            missed: 0,
            burst: BurstTotals::default(),
            frame,
        }
    }

    pub(super) fn fields(self) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("window_kind".into(), self.slot.name().into());
        fields.insert("activity".into(), self.activity.name().into());
        if let Some(site) = self.frame.site {
            fields.insert("component".into(), component(site).into());
            fields.insert("request_line".into(), site.line().into());
        }
        fields.insert(
            "target_hz".into(),
            rate(1, self.frame.budget_ns / 1_000).into(),
        );
        fields.insert("work_us".into(), (self.frame.work_ns / 1_000).into());
        if self.gap_us == 0 {
            return fields;
        }
        fields.insert(
            "fps_source".into(),
            if self.displayed {
                "displayed"
            } else {
                "submitted"
            }
            .into(),
        );
        fields.insert("fps".into(), rate(1, self.gap_us).into());
        fields.insert("frame_gap_us".into(), self.gap_us.into());
        let waits = self.frame.waits;
        fields.insert("pre_draw_wait_us".into(), waits.pre_draw_us.into());
        fields.insert("between_frames_us".into(), waits.between_frames_us.into());
        fields.insert("missed_refreshes".into(), self.missed.into());
        if self.burst.frames > 0 {
            fields.insert("burst_frames".into(), self.burst.frames.into());
            fields.insert("burst_missed".into(), self.burst.missed.into());
            fields.insert("burst_worst_gap_us".into(), self.burst.worst_gap_us.into());
        }
        fields
    }
}
