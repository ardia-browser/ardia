use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, Point, Radians, ScrollHandle, TouchPhase, Window, px,
};
use serde_json::{Value as JsonValue, json};

use crate::materialize::gesture_phase;

pub const ANSWER_TIMEOUT: Duration = Duration::from_millis(600);
const MAX_STEP: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomLimits {
    min: f32,
    max: f32,
}

impl ZoomLimits {
    pub fn new(min: Option<f64>, max: Option<f64>) -> Self {
        let usable = |value: Option<f64>| {
            value
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0)
        };
        Self {
            min: usable(min).unwrap_or(f32::MIN_POSITIVE).min(1.0),
            max: usable(max).unwrap_or(f32::MAX).max(1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomAnswer {
    pub gesture: u32,
    pub scale: f32,
}

impl ZoomAnswer {
    pub fn new(gesture: Option<f64>, scale: Option<f64>) -> Option<Self> {
        let scale = scale? as f32;
        (scale.is_finite() && scale > 0.0).then_some(Self {
            gesture: gesture? as u32,
            scale,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomGesture {
    pub id: u32,
    pub scale: f32,
    pub at: Point<Pixels>,
    pub ended: bool,
    ends: u32,
    limits: ZoomLimits,
}

impl ZoomGesture {
    pub fn payload(&self, phase: TouchPhase) -> JsonValue {
        json!({
            "gesture": self.id,
            "scale": self.scale,
            "localX": f32::from(self.at.x),
            "localY": f32::from(self.at.y),
            "phase": gesture_phase(phase),
        })
    }
}

#[derive(Default)]
pub struct LiveZoom {
    started: Cell<u32>,
    gesture: Cell<Option<ZoomGesture>>,
}

impl LiveZoom {
    pub fn pinch(
        &self,
        delta: f32,
        phase: TouchPhase,
        at: Point<Pixels>,
        limits: ZoomLimits,
    ) -> Option<ZoomGesture> {
        let ended = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let current = match self.gesture.get() {
            Some(gesture) => gesture,
            None if ended => return None,
            None => {
                let id = self.started.get().wrapping_add(1).max(1);
                self.started.set(id);
                ZoomGesture {
                    id,
                    scale: 1.0,
                    at,
                    ended: false,
                    ends: 0,
                    limits,
                }
            }
        };
        let step = if delta.is_finite() { delta } else { 0.0 };
        let scale = (current.scale * step.clamp(-MAX_STEP, MAX_STEP).exp())
            .clamp(current.limits.min, current.limits.max);
        let gesture = ZoomGesture {
            scale,
            ended,
            ends: current.ends + u32::from(ended),
            ..current
        };
        self.gesture.set(Some(gesture));
        Some(gesture)
    }

    pub fn drawn(&self, answer: Option<ZoomAnswer>) -> Option<(Point<Pixels>, f32)> {
        let gesture = self.gesture.get()?;
        let drawn = answer
            .filter(|answer| answer.gesture == gesture.id)
            .map_or(1.0, |answer| answer.scale);
        if gesture.ended && drawn == gesture.scale {
            self.gesture.set(None);
            return None;
        }
        Some((gesture.at, gesture.scale / drawn))
            .filter(|(_, scale)| scale.is_finite() && *scale > 0.0)
    }

    pub fn forget(&self) {
        self.gesture.set(None);
    }

    pub fn give_up(&self, unanswered: ZoomGesture) -> bool {
        let stuck = self.gesture.get() == Some(unanswered) && unanswered.ended;
        if stuck {
            self.gesture.set(None);
        }
        stuck
    }
}

fn still_axis(at: f32, scale: f32, content: (f32, f32), view: f32, centered: bool) -> f32 {
    let (start, end) = content;
    let room = 1.0 - scale;
    if room.abs() < 1e-6 {
        return at;
    }
    if centered {
        return view / 2.0;
    }
    let moved = |edge: f32| at + (edge - at) * scale;
    let (first, last) = (moved(start), moved(end));
    if last - first <= view {
        (view / 2.0 - (start + end) / 2.0 * scale) / room
    } else if first > 0.0 {
        -start * scale / room
    } else if last < view {
        (view - end * scale) / room
    } else {
        at
    }
}

pub fn still_point(
    at: Point<Pixels>,
    scale: f32,
    content: Bounds<Pixels>,
    view: Bounds<Pixels>,
    centered: bool,
) -> Point<Pixels> {
    let start = content.origin - view.origin;
    let end = start + Point::new(content.size.width, content.size.height);
    let across = (f32::from(start.x), f32::from(end.x));
    let down = (f32::from(start.y), f32::from(end.y));
    let x = still_axis(at.x.into(), scale, across, view.size.width.into(), centered);
    let y = still_axis(at.y.into(), scale, down, view.size.height.into(), false);
    view.origin + Point::new(px(x), px(y))
}

fn content_in(handle: &ScrollHandle) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let (view, children) = handle.bounds_snapshot();
    let content = children
        .into_iter()
        .reduce(|all, child| all.union(&child))
        .unwrap_or(view);
    (content + handle.offset(), view)
}

pub struct Magnified {
    child: AnyElement,
    handle: ScrollHandle,
    still: Rc<Cell<Option<Point<Pixels>>>>,
    at: Point<Pixels>,
    scale: f32,
    centered: bool,
}

pub fn magnified(
    child: AnyElement,
    handle: &ScrollHandle,
    (at, scale): (Point<Pixels>, f32),
    centered: bool,
    still: &Rc<Cell<Option<Point<Pixels>>>>,
) -> Magnified {
    Magnified {
        child,
        handle: handle.clone(),
        still: Rc::clone(still),
        at,
        scale,
        centered,
    }
}

impl Element for Magnified {
    type RequestLayoutState = ();
    type PrepaintState = Point<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let origin = self.still.get().unwrap_or_else(|| {
            let (content, view) = content_in(&self.handle);
            still_point(self.at, self.scale, content, view, self.centered)
        });
        self.still.set(Some(origin));
        let child = &mut self.child;
        window.with_transform(origin, self.scale, Radians(0.0), |window| {
            child.prepaint(window, cx);
        });
        origin
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        origin: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_transform(*origin, self.scale, Radians(0.0), |window| {
            child.paint(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    fn at() -> Point<Pixels> {
        point(px(60.0), px(70.0))
    }

    fn limits() -> ZoomLimits {
        ZoomLimits::new(Some(0.25), Some(4.0))
    }

    fn answered(gesture: ZoomGesture) -> Option<ZoomAnswer> {
        ZoomAnswer::new(Some(f64::from(gesture.id)), Some(f64::from(gesture.scale)))
    }

    #[test]
    fn a_pinch_draws_only_what_the_view_has_not_answered_yet() {
        let zoom = LiveZoom::default();
        let first = zoom
            .pinch(0.2, TouchPhase::Started, at(), limits())
            .unwrap();
        assert_eq!(zoom.drawn(None), Some((at(), first.scale)));
        let second = zoom
            .pinch(0.1, TouchPhase::Moved, point(px(0.0), px(0.0)), limits())
            .unwrap();
        assert_eq!((second.id, second.at), (first.id, at()));
        let (_, rest) = zoom.drawn(answered(first)).unwrap();
        assert!((rest - 0.1_f32.exp()).abs() < 1e-5);
        assert_eq!(zoom.drawn(answered(second)), Some((at(), 1.0)));
        let last = zoom.pinch(0.0, TouchPhase::Ended, at(), limits()).unwrap();
        assert!(last.ended);
        assert_eq!(zoom.drawn(answered(last)), None);
        let next = zoom
            .pinch(0.1, TouchPhase::Started, at(), limits())
            .unwrap();
        assert_eq!(next.id, last.id + 1);
        assert_eq!(zoom.drawn(answered(last)), Some((at(), next.scale)));
    }

    #[test]
    fn a_second_pinch_is_never_given_up_for_the_first() {
        let zoom = LiveZoom::default();
        zoom.pinch(0.2, TouchPhase::Started, at(), limits());
        let first = zoom.pinch(0.0, TouchPhase::Ended, at(), limits()).unwrap();
        zoom.pinch(0.0, TouchPhase::Started, at(), limits());
        let second = zoom.pinch(0.0, TouchPhase::Ended, at(), limits()).unwrap();
        assert_eq!(first.scale, second.scale);
        assert!(!zoom.give_up(first));
        assert!(zoom.give_up(second));
    }

    #[test]
    fn a_pinch_stops_at_the_views_limits_and_survives_odd_numbers() {
        let zoom = LiveZoom::default();
        for _ in 0..40 {
            zoom.pinch(0.4, TouchPhase::Moved, at(), limits());
        }
        assert_eq!(zoom.drawn(None), Some((at(), 4.0)));
        for _ in 0..80 {
            zoom.pinch(-9.0, TouchPhase::Moved, at(), limits());
        }
        assert_eq!(zoom.drawn(None), Some((at(), 0.25)));
        zoom.pinch(f32::NAN, TouchPhase::Moved, at(), limits());
        assert_eq!(zoom.drawn(None), Some((at(), 0.25)));
        assert_eq!(
            ZoomLimits::new(Some(f64::NAN), Some(-3.0)),
            ZoomLimits::new(None, None)
        );
        assert_eq!(ZoomAnswer::new(Some(1.0), Some(0.0)), None);
    }

    #[test]
    fn the_fingers_stay_put_and_the_content_never_leaves_its_edges() {
        let view = Bounds::new(point(px(10.0), px(20.0)), size(px(800.0), px(600.0)));
        let content = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(view.origin + point(px(x), px(y)), size(px(w), px(h)))
        };
        let shown = |content: Bounds<Pixels>, scale: f32, centered: bool| {
            let still = still_point(at(), scale, content, view, centered) - view.origin;
            let start = content.origin - view.origin;
            let edge = |still: Pixels, start: Pixels| {
                f32::from(still) + (f32::from(start) - f32::from(still)) * scale
            };
            (
                edge(still.x, start.x),
                edge(still.y, start.y),
                f32::from(content.size.width) * scale,
                f32::from(content.size.height) * scale,
            )
        };
        let middle = content(-500.0, -4000.0, 3000.0, 90_000.0);
        assert_eq!(
            still_point(at(), 1.1, middle, view, false),
            view.origin + at()
        );
        for scale in [0.5_f32, 0.8, 0.99, 1.0, 1.01, 1.4, 2.0] {
            for x in [0.0_f32, -40.0, -400.0] {
                for y in [0.0_f32, -30.0, -1400.0] {
                    let (left, top, w, h) = shown(content(x, y, 1200.0, 2000.0), scale, false);
                    if scale == 1.0 {
                        continue;
                    }
                    for (edge, long, room) in [(left, w, 800.0_f32), (top, h, 600.0)] {
                        if long <= room {
                            assert!((edge - (room - long) / 2.0).abs() < 0.05);
                        } else {
                            assert!(edge < 0.05 && edge + long > room - 0.05);
                        }
                    }
                }
            }
        }
        let (left, _, w, _) = shown(content(0.0, 0.0, 800.0, 2000.0), 1.2, true);
        assert!((left + w / 2.0 - 400.0).abs() < 0.05);
    }

    #[test]
    fn every_short_gesture_settles_once_it_is_answered_or_given_up() {
        let phases = [
            TouchPhase::Started,
            TouchPhase::Moved,
            TouchPhase::Ended,
            TouchPhase::Cancelled,
        ];
        for steps in 0..phases.len().pow(5) {
            for answers in 0..32_u32 {
                let zoom = LiveZoom::default();
                let mut rest = steps;
                let mut last = None;
                for step in 0..5 {
                    let phase = phases[rest % phases.len()];
                    rest /= phases.len();
                    last = zoom.pinch(0.1, phase, at(), limits()).or(last);
                    if answers & (1 << step) != 0 {
                        zoom.drawn(last.and_then(answered));
                    }
                }
                let Some(gesture) = last else {
                    assert_eq!(zoom.drawn(None), None);
                    continue;
                };
                if gesture.ended && answers & 1 == 0 {
                    zoom.give_up(gesture);
                    assert_eq!(zoom.drawn(None), None);
                } else if gesture.ended {
                    assert_eq!(zoom.drawn(answered(gesture)), None);
                } else {
                    assert!(!zoom.give_up(gesture));
                    assert_eq!(zoom.drawn(answered(gesture)), Some((at(), 1.0)));
                }
            }
        }
    }
}
