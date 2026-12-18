use gpui_apple::display_link::MetalFrameSource as AppleFrameSource;
use objc2::MainThreadMarker;
use objc2_quartz_core::{CAFrameRateRange, CAMetalDisplayLinkUpdate, CAMetalLayer};
use std::{cell::Cell, sync::OnceLock};

const FRAME_LATENCY_ENV: &str = "ARDIA_GPUI_FRAME_LATENCY";
const DEFAULT_FRAME_LATENCY: f32 = 2.0;
const FRAME_RATE_ENV: &str = "ARDIA_GPUI_FRAME_RATE";
const SYSTEM_FRAME_RATE: &str = "system";
const LOWEST_DISPLAY_HZ: f64 = 1.0;
const HIGHEST_DISPLAY_HZ: f64 = 1000.0;
const FLOOR_SHARE_OF_DISPLAY_HZ: f32 = 2.0 / 3.0;

fn metal_display_link_enabled(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

/// How many refreshes ahead each frame targets, read once per process.
///
/// Two frames by default, as upstream; `ARDIA_GPUI_FRAME_LATENCY` overrides it within the
/// one to three frames `CAMetalDisplayLink` accepts.
pub fn preferred_frame_latency() -> f32 {
    static LATENCY: OnceLock<f32> = OnceLock::new();
    *LATENCY.get_or_init(|| parse_frame_latency(std::env::var(FRAME_LATENCY_ENV).ok().as_deref()))
}

fn parse_frame_latency(value: Option<&str>) -> f32 {
    value
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|latency| latency.is_finite())
        .map_or(DEFAULT_FRAME_LATENCY, |latency| latency.clamp(1.0, 3.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayFrameRate {
    pub minimum: f32,
    pub maximum: f32,
    pub preferred: f32,
}

pub fn follows_system_frame_rate() -> bool {
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    *SYSTEM.get_or_init(|| parse_follows_system(std::env::var(FRAME_RATE_ENV).ok().as_deref()))
}

fn parse_follows_system(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim().eq_ignore_ascii_case(SYSTEM_FRAME_RATE))
}

pub fn display_frame_rate(display_hz: f64) -> Option<DisplayFrameRate> {
    if !display_hz.is_finite() || display_hz < LOWEST_DISPLAY_HZ {
        return None;
    }
    let maximum = display_hz.min(HIGHEST_DISPLAY_HZ).round() as f32;
    Some(DisplayFrameRate {
        minimum: (maximum * FLOOR_SHARE_OF_DISPLAY_HZ).floor().max(1.0),
        maximum,
        preferred: maximum,
    })
}

fn apply_frame_rate(link: &AppleFrameSource, display_hz: f64) {
    if follows_system_frame_rate() {
        return;
    }
    if let Some(rate) = display_frame_rate(display_hz) {
        link.set_preferred_frame_rate_range(CAFrameRateRange::new(
            rate.minimum,
            rate.maximum,
            rate.preferred,
        ));
    }
}

pub struct MetalFrameSource {
    inner: AppleFrameSource,
    paused: Cell<bool>,
}

impl MetalFrameSource {
    pub fn is_available() -> bool {
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        *AVAILABLE.get_or_init(|| {
            metal_display_link_enabled(
                std::env::var("ARDIA_GPUI_METAL_DISPLAY_LINK")
                    .ok()
                    .as_deref(),
            ) && AppleFrameSource::is_available()
        })
    }

    pub fn new(
        layer: &CAMetalLayer,
        main_thread: MainThreadMarker,
        display_hz: f64,
        callback: impl Fn(&CAMetalDisplayLinkUpdate) + 'static,
    ) -> Option<Self> {
        if !Self::is_available() {
            return None;
        }
        let inner = AppleFrameSource::new_with_frame_latency(
            layer,
            main_thread,
            Some(preferred_frame_latency()),
            callback,
        )?;
        apply_frame_rate(&inner, display_hz);
        inner.set_paused(true);
        Some(Self {
            inner,
            paused: Cell::new(true),
        })
    }

    pub fn set_paused(&self, paused: bool) {
        if self.paused.replace(paused) != paused {
            self.inner.set_paused(paused);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.get()
    }

    pub fn frame_latency(&self) -> f32 {
        self.inner.frame_latency()
    }

    pub fn follow_display(&self, display_hz: f64) {
        apply_frame_rate(&self.inner, display_hz);
    }

    pub fn frame_rate(&self) -> DisplayFrameRate {
        let range = self.inner.preferred_frame_rate_range();
        DisplayFrameRate {
            minimum: range.minimum,
            maximum: range.maximum,
            preferred: range.preferred,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_latency_defaults_to_two_frames_and_clamps_overrides() {
        assert_eq!(parse_frame_latency(None), 2.0);
        assert_eq!(parse_frame_latency(Some("1")), 1.0);
        assert_eq!(parse_frame_latency(Some(" 1.5 ")), 1.5);
        assert_eq!(parse_frame_latency(Some("0")), 1.0);
        assert_eq!(parse_frame_latency(Some("9")), 3.0);
        assert_eq!(parse_frame_latency(Some("NaN")), 2.0);
        assert_eq!(parse_frame_latency(Some("fast")), 2.0);
    }

    #[test]
    fn a_promotion_display_asks_for_its_full_rate_with_a_floor_of_two_thirds() {
        assert_eq!(
            display_frame_rate(120.0),
            Some(DisplayFrameRate {
                minimum: 80.0,
                maximum: 120.0,
                preferred: 120.0,
            })
        );
    }

    #[test]
    fn a_sixty_hertz_display_asks_for_sixty() {
        assert_eq!(
            display_frame_rate(60.0),
            Some(DisplayFrameRate {
                minimum: 40.0,
                maximum: 60.0,
                preferred: 60.0,
            })
        );
    }

    #[test]
    fn an_unknown_display_rate_leaves_the_system_default() {
        for hz in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(display_frame_rate(hz), None, "{hz}");
        }
        assert_eq!(
            display_frame_rate(5000.0).map(|rate| rate.maximum),
            Some(1000.0)
        );
    }

    #[test]
    fn only_the_word_system_keeps_the_system_frame_rate() {
        assert!(!parse_follows_system(None));
        assert!(parse_follows_system(Some(" System ")));
        assert!(!parse_follows_system(Some("120")));
    }

    #[test]
    fn only_zero_forces_core_video() {
        assert!(metal_display_link_enabled(None));
        assert!(metal_display_link_enabled(Some("1")));
        assert!(!metal_display_link_enabled(Some("0")));
        assert!(!metal_display_link_enabled(Some(" 0 ")));
    }
}
