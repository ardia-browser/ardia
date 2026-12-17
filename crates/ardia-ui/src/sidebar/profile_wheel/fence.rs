use gpui::{
    AnyElement, App, Bounds, Element, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    Pixels, Window, point,
};

use crate::scale::{points, px};

pub(super) struct Fenced {
    child: AnyElement,
    center: f32,
    low: f32,
    high: f32,
}

pub(super) fn fenced(child: impl IntoElement, center: f32, low: f32, high: f32) -> Fenced {
    Fenced {
        child: child.into_any_element(),
        center,
        low,
        high,
    }
}

pub(super) fn fenced_left(width: f32, center: f32, low: f32, high: f32) -> f32 {
    (center - width / 2.0).min(high - width).max(low)
}

impl Element for Fenced {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let left = fenced_left(points(bounds.size.width), self.center, self.low, self.high);
        let child = &mut self.child;
        window.with_element_offset(point(px(left), px(0.0)), |window| {
            child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
