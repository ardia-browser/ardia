use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_state::{TabId, windows::Popover};
use gpui::Window;

use crate::primitives::tokens::{Curve, duration};
use crate::window::layout::Rect;

#[derive(Clone, Debug, PartialEq)]
pub struct SitePanelAnchor {
    pub tab: TabId,
    pub bounds: Rect,
}

#[derive(Clone, Debug)]
struct PanelFade {
    popover: Popover,
    anchor: Option<SitePanelAnchor>,
    from: f32,
    to: f32,
    started: Instant,
    span: Duration,
    curve: Curve,
}

impl PanelFade {
    fn start(
        popover: Popover,
        from: f32,
        to: f32,
        base: Duration,
        curve: Curve,
        now: Instant,
        still: bool,
    ) -> Self {
        let distance = (to - from).abs();
        let ms = if still || distance < 1e-4 {
            0
        } else {
            ((base.as_millis() as f32) * distance).round().max(1.0) as u64
        };
        Self {
            popover,
            anchor: None,
            from,
            to,
            started: now,
            span: Duration::from_millis(ms),
            curve,
        }
    }

    fn value(&self, now: Instant, still: bool) -> f32 {
        if still || self.span.is_zero() {
            return self.to;
        }
        let t = (now.saturating_duration_since(self.started).as_secs_f32()
            / self.span.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = self.curve.ease(t);
        (self.from + (self.to - self.from) * eased).clamp(0.0, 1.0)
    }

    fn running(&self, now: Instant, still: bool) -> bool {
        !still && !self.span.is_zero() && now.saturating_duration_since(self.started) < self.span
    }

    fn matches(&self, popover: &Popover, anchor: Option<&SitePanelAnchor>) -> bool {
        &self.popover == popover
            && match (&self.anchor, anchor) {
                (Some(current), Some(next)) => current.tab == next.tab,
                _ => true,
            }
    }

    fn anchored(mut self, anchor: Option<SitePanelAnchor>) -> Self {
        self.anchor = anchor;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct SitePanelMotion {
    active: Option<PanelFade>,
    leaving: Option<PanelFade>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SitePanelFrame {
    pub active: Option<(Popover, f32)>,
    pub leaving: Option<(Popover, f32)>,
    pub active_anchor: Option<SitePanelAnchor>,
    pub leaving_anchor: Option<SitePanelAnchor>,
    pub active_open: bool,
    pub running: bool,
}

impl SitePanelMotion {
    pub fn update(
        &mut self,
        shown: Option<&Popover>,
        anchor: Option<SitePanelAnchor>,
        now: Instant,
        still: bool,
    ) -> SitePanelFrame {
        match (self.active.as_mut(), shown) {
            (Some(cur), Some(next)) if cur.matches(next, anchor.as_ref()) => {
                if cur.to < 0.5 {
                    let at = cur.value(now, still);
                    *cur = PanelFade::start(
                        next.clone(),
                        at,
                        1.0,
                        duration::base(),
                        Curve::Enter,
                        now,
                        still,
                    );
                }
                cur.anchor = anchor;
            }
            (Some(cur), Some(next)) => {
                let recovered = self
                    .leaving
                    .as_ref()
                    .filter(|leaving| leaving.matches(next, anchor.as_ref()))
                    .map_or(0.0, |leaving| leaving.value(now, still));
                let at = cur.value(now, still);
                if at > 0.0 && !still {
                    self.leaving = Some(
                        PanelFade::start(
                            cur.popover.clone(),
                            at,
                            0.0,
                            duration::fast(),
                            Curve::Exit,
                            now,
                            still,
                        )
                        .anchored(cur.anchor.clone()),
                    );
                } else {
                    self.leaving = None;
                }
                *cur = PanelFade::start(
                    next.clone(),
                    recovered,
                    1.0,
                    duration::base(),
                    Curve::Enter,
                    now,
                    still,
                )
                .anchored(anchor);
            }
            (None, Some(next)) => {
                let recovered = self
                    .leaving
                    .take_if(|leaving| leaving.matches(next, anchor.as_ref()))
                    .map_or(0.0, |leaving| leaving.value(now, still));
                self.active = Some(
                    PanelFade::start(
                        next.clone(),
                        recovered,
                        1.0,
                        duration::base(),
                        Curve::Enter,
                        now,
                        still,
                    )
                    .anchored(anchor),
                );
            }
            (Some(cur), None) => {
                if cur.to > 0.5 {
                    let at = cur.value(now, still);
                    *cur = PanelFade::start(
                        cur.popover.clone(),
                        at,
                        0.0,
                        duration::fast(),
                        Curve::Exit,
                        now,
                        still,
                    )
                    .anchored(cur.anchor.clone());
                }
                if !cur.running(now, still) && cur.value(now, still) <= 0.0 {
                    self.active = None;
                }
            }
            (None, None) => {}
        }
        if let Some(leaving) = &self.leaving
            && !leaving.running(now, still)
            && leaving.value(now, still) <= 0.0
        {
            self.leaving = None;
        }
        let running = self.active.as_ref().is_some_and(|p| p.running(now, still))
            || self.leaving.as_ref().is_some_and(|p| p.running(now, still));
        SitePanelFrame {
            active: self
                .active
                .as_ref()
                .map(|p| (p.popover.clone(), p.value(now, still))),
            leaving: self
                .leaving
                .as_ref()
                .map(|p| (p.popover.clone(), p.value(now, still))),
            active_anchor: self.active.as_ref().and_then(|fade| fade.anchor.clone()),
            leaving_anchor: self.leaving.as_ref().and_then(|fade| fade.anchor.clone()),
            active_open: self.active.as_ref().is_some_and(|fade| fade.to > 0.5),
            running,
        }
    }
}

crate::window::forget::window_state! {
    static SITE_PANELS: HashMap<String, SitePanelMotion>;
}

pub fn site_panels(
    window_key: &str,
    popover: Option<&Popover>,
    anchor: Option<SitePanelAnchor>,
    immediate: bool,
    now: Instant,
    window: &mut Window,
) -> SitePanelFrame {
    let shown = popover.filter(|p| crate::site::render::fades_when_closed(p));
    let still = immediate || crate::sidebar::motion_clock::still();
    let frame = SITE_PANELS.with(|panels| {
        panels
            .borrow_mut()
            .entry(window_key.to_owned())
            .or_default()
            .update(shown, anchor, now, still)
    });
    if frame.running {
        window.request_animation_frame();
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_controls_keep_their_latest_owner_and_anchor_when_replaced() {
        let mut motion = SitePanelMotion::default();
        let start = Instant::now();
        let moved = start + Duration::from_secs(1);
        let left = SitePanelAnchor {
            tab: TabId::new("left"),
            bounds: Rect::new(120., 8., 20., 20.),
        };
        let resized = SitePanelAnchor {
            bounds: Rect::new(220., 8., 20., 20.),
            ..left.clone()
        };
        let right = SitePanelAnchor {
            tab: TabId::new("right"),
            bounds: Rect::new(620., 8., 20., 20.),
        };
        let kind = Some(&Popover::SiteControls);
        motion.update(kind, Some(left), start, false);
        let open = motion.update(kind, Some(resized.clone()), moved, false);
        assert_eq!(open.active_anchor, Some(resized.clone()));
        let closed = motion.update(None, None, moved, false);
        assert_eq!(closed.active_anchor, Some(resized.clone()));
        assert!(!closed.active_open);
        let switched = motion.update(kind, Some(right.clone()), moved, false);
        assert_eq!(switched.leaving_anchor, Some(resized));
        assert_eq!(switched.active_anchor, Some(right));
        assert!(switched.active_open);

        let mut zoom = SitePanelMotion::default();
        zoom.update(Some(&Popover::Zoom), None, start, false);
        let promoted = zoom.update(
            Some(&Popover::Zoom),
            Some(SitePanelAnchor {
                tab: TabId::new("left"),
                bounds: Rect::new(300., 8., 20., 20.),
            }),
            moved,
            false,
        );
        assert!(promoted.leaving.is_none());
        assert!(promoted.active_open);
        zoom.update(None, None, moved, false);
        let reopened = zoom.update(Some(&Popover::Zoom), None, moved, false);
        assert!(reopened.leaving.is_none());
        assert!(reopened.active_open);
    }
}
