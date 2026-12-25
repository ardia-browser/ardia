#![cfg(kani)]
#![allow(dead_code)]

mod desktop;
mod row_frames;

mod sidebar {
    pub(crate) mod drag {
        pub(crate) use crate::row_frames::DropSpot;
    }
}

type TabId = u8;
type WindowId = u8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollPhase {
    None,
    MayBegin,
    Began,
    Changed,
    Stationary,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HistoryDirection {
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwipePhase {
    Began,
    Changed,
    Ended,
    Cancelled,
    Swipe,
}

#[derive(Clone, Debug, PartialEq)]
struct PageSwipe {
    tab: TabId,
    phase: SwipePhase,
    direction: HistoryDirection,
    distance: f32,
    dy: f32,
    velocity: f32,
}

#[path = "../src/sidebar/pager/landing.rs"]
mod landing;
#[path = "../../ardia-app/src/page_swipe/owner.rs"]
mod owner;
#[path = "../src/swipe_pager.rs"]
mod swipe_pager;
#[path = "../src/window/swipe_tracker.rs"]
mod swipe_tracker;

extern crate self as gpui;
#[derive(Clone, Copy, PartialEq, Eq)]
enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[path = "../../../third_party/gpui/gpui_macos/src/window/drawable_budget.rs"]
mod drawable_budget;
use drawable_budget::PRESENT_RETRIES;
mod layout_writes {
    pub fn in_layout_or_display_callback() -> bool {
        false
    }
}
#[path = "../../../third_party/gpui/gpui_macos/src/window/commit_request.rs"]
mod commit_request;
#[path = "../../../third_party/gpui/gpui_macos/src/display_link/demand.rs"]
mod demand;
mod display_link {
    pub(crate) use crate::demand::FrameDemand;
}
#[path = "../../../third_party/gpui/gpui_macos/src/window/frame_sequences.rs"]
mod frame_sequences;
#[path = "../../../third_party/gpui/gpui_macos/src/display_link/vsync_clock.rs"]
mod vsync_clock;
#[path = "../../../third_party/gpui/gpui_macos/src/display_link/gesture_mode.rs"]
mod gesture_mode;

#[kani::proof]
#[kani::unwind(6)]
fn frame_progress() {
    frame_sequences::check(kani::any());
}

#[path = "../src/primitives/ambient/hold.rs"]
mod ambient_hold;
#[path = "../../ardia-profile/src/record/cadence/waits.rs"]
mod frame_waits;

#[path = "../src/window/swipe_overlay/activity.rs"]
mod activity;
#[path = "../src/window/profile_pager/intent.rs"]
mod intent;

#[path = "../../ardia-app/src/hidden_frames/batch.rs"]
mod hidden_frames;
#[path = "../../ardia-app/src/history_sync/load.rs"]
mod load;
#[path = "../../ardia-app/src/screen_capture/lifecycle.rs"]
mod screen_capture_lifecycle;

#[kani::proof]
fn acquisition_budget() {
    frame_sequences::acquisition(kani::any(), kani::any(), kani::any(), kani::any());
}

#[path = "../../../third_party/gpui/gpui_apple/src/fast/ascii_tables.rs"]
mod ascii_tables;

#[kani::proof]
#[kani::unwind(8)]
fn ascii_table_slots() {
    ascii_tables::check::<4, 6>(kani::any());
}

#[path = "../../../third_party/gpui/gpui_apple/src/metal_renderer/transaction_wait.rs"]
mod transaction_wait;

#[kani::proof]
fn chrome_completion_budget() {
    use std::time::Duration;
    let deferred = kani::any();
    let chrome = kani::any();
    let interval: f64 = kani::any();
    let wait = kani::any::<bool>().then(|| Duration::from_millis(kani::any::<u16>().into()));
    let actual = transaction_wait::budget(deferred, chrome, interval, wait);
    if let Some(wait) = wait {
        assert_eq!(actual, wait);
    } else if !deferred {
        assert_eq!(actual, Duration::from_millis(50));
    } else if chrome {
        assert_eq!(actual, Duration::ZERO);
    } else if interval.is_finite() && interval >= 1.0 / 60.5 {
        assert_eq!(actual, Duration::from_millis(8));
    } else {
        assert_eq!(actual, Duration::from_millis(2));
    }
}

#[path = "../../../third_party/gpui/gpui/src/scene/glass_holes.rs"]
mod glass_holes;

#[kani::proof]
fn glass_hole_clip_preserves_bounds_and_valid_radii() {
    let bounds: [f32; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let mask: [f32; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let radii: [f32; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    if let Some(hole) = glass_holes::clip_hole(bounds, mask, radii) {
        assert!(hole.left.is_finite() && hole.top.is_finite());
        assert!(hole.right.is_finite() && hole.bottom.is_finite());
        assert!(hole.right > hole.left && hole.bottom > hole.top);
        assert!(hole.left >= bounds[0] && hole.left >= mask[0]);
        assert!(hole.top >= bounds[1] && hole.top >= mask[1]);
        assert!(hole.right <= bounds[2] && hole.right <= mask[2]);
        assert!(hole.bottom <= bounds[3] && hole.bottom <= mask[3]);
        let max_r = ((hole.right - hole.left).min(hole.bottom - hole.top) * 0.5).max(0.0);
        for r in hole.radii {
            assert!(r.is_finite() && r >= 0.0 && r <= max_r);
        }
    }
}

#[kani::proof]
fn glass_hole_inscribed_bands_lie_inside_rounded_rect() {
    let left: f32 = kani::any();
    let top: f32 = kani::any();
    let w: f32 = kani::any();
    let h: f32 = kani::any();
    kani::assume(left.is_finite() && left.abs() <= 4096.0);
    kani::assume(top.is_finite() && top.abs() <= 4096.0);
    kani::assume(w.is_finite() && w > 0.0 && w <= 4096.0);
    kani::assume(h.is_finite() && h > 0.0 && h <= 4096.0);
    let bounds = [left, top, left + w, top + h];
    let radii: [f32; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let Some(hole) = glass_holes::clip_hole(bounds, bounds, radii) else {
        return;
    };
    let px: f32 = kani::any();
    let py: f32 = kani::any();
    kani::assume(px.is_finite() && py.is_finite());
    for band in glass_holes::inscribed_bands(hole) {
        if band[2] > band[0]
            && band[3] > band[1]
            && px >= band[0]
            && px <= band[2]
            && py >= band[1]
            && py <= band[3]
        {
            assert!(glass_holes::point_in_rounded_rect(px, py, hole));
        }
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn glass_hole_full_cover_is_sound_for_any_point() {
    let sx0: f32 = kani::any();
    let sy0: f32 = kani::any();
    let sw: f32 = kani::any();
    let sh: f32 = kani::any();
    kani::assume(sx0.is_finite() && sx0 >= -1024.0 && sx0 <= 1024.0);
    kani::assume(sy0.is_finite() && sy0 >= -1024.0 && sy0 <= 1024.0);
    kani::assume(sw.is_finite() && sw > 0.0 && sw <= 1024.0);
    kani::assume(sh.is_finite() && sh > 0.0 && sh <= 1024.0);
    let surface = [sx0, sy0, sx0 + sw, sy0 + sh];

    let mut holes = [glass_holes::HoleRect {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
        radii: [0.0; 4],
    }; 2];
    for hole in &mut holes {
        let hx0: f32 = kani::any();
        let hy0: f32 = kani::any();
        let hw: f32 = kani::any();
        let hh: f32 = kani::any();
        let r: f32 = kani::any();
        kani::assume(hx0.is_finite() && hx0 >= -1024.0 && hx0 <= 1024.0);
        kani::assume(hy0.is_finite() && hy0 >= -1024.0 && hy0 <= 1024.0);
        kani::assume(hw.is_finite() && hw > 0.0 && hw <= 2048.0);
        kani::assume(hh.is_finite() && hh > 0.0 && hh <= 2048.0);
        kani::assume(r.is_finite() && r >= 0.0 && r <= 64.0);
        let b = [hx0, hy0, hx0 + hw, hy0 + hh];
        let Some(clipped) = glass_holes::clip_hole(b, b, [r, r, r, r]) else {
            return;
        };
        *hole = clipped;
    }

    let px: f32 = kani::any();
    let py: f32 = kani::any();
    kani::assume(px.is_finite() && py.is_finite());
    kani::assume(px >= surface[0] && px <= surface[2] && py >= surface[1] && py <= surface[3]);

    if glass_holes::rect_fully_covered(surface, &holes) {
        assert!(
            glass_holes::point_in_rounded_rect(px, py, holes[0])
                || glass_holes::point_in_rounded_rect(px, py, holes[1])
        );
    }
}
