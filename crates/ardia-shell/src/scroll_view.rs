use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, App, Bounds, Context, Pixels, Point, Window, div, point, prelude::*, px};
use serde_json::json;

use crate::live_zoom::{ANSWER_TIMEOUT, LiveZoom, ZoomAnswer, ZoomGesture, ZoomLimits, magnified};
use crate::materialize::{gesture_phase, pinch_payload, scroll_payload};
use crate::{Coalesce, NativeWidget, WidgetContext, WidgetEmitter};

pub struct ScrollViewWidget;

#[derive(Clone, Copy, PartialEq)]
struct Viewport {
    bounds: Bounds<Pixels>,
    offset: Point<Pixels>,
    max: Point<Pixels>,
    scale: f32,
}

impl Viewport {
    fn payload(self) -> serde_json::Value {
        let size = self.bounds.size;
        json!({
            "scrollTop": -f32::from(self.offset.y),
            "scrollLeft": -f32::from(self.offset.x),
            "viewportWidth": f32::from(size.width),
            "viewportHeight": f32::from(size.height),
            "contentWidth": f32::from(size.width + self.max.x),
            "contentHeight": f32::from(size.height + self.max.y),
            "scaleFactor": self.scale,
        })
    }
}

#[derive(Default)]
struct ScrollState {
    handle: gpui::ScrollHandle,
    nonce: Cell<Option<f64>>,
    last: Cell<Option<Viewport>>,
    zoom: Rc<LiveZoom>,
}

impl ScrollState {
    fn give_up_unanswered(&self, gesture: ZoomGesture, cx: &Context<Self>) {
        let zoom = self.zoom.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ANSWER_TIMEOUT).await;
            if zoom.give_up(gesture) {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn scroll_to(&self, nonce: Option<f64>, left: Option<f64>, top: Option<f64>) {
        if self.nonce.replace(nonce) == nonce || nonce.is_none() {
            return;
        }
        let offset = self.handle.offset();
        let axis = |value: Option<f64>, current| {
            value.map_or(current, |n| px(-n.clamp(0.0, f32::MAX as f64) as f32))
        };
        self.handle
            .set_offset(point(axis(left, offset.x), axis(top, offset.y)));
    }

    fn report(&self, scale: f32, emitter: &WidgetEmitter) {
        let viewport = Viewport {
            bounds: self.handle.bounds(),
            offset: self.handle.offset(),
            max: self.handle.max_offset(),
            scale,
        };
        if self.last.get() != Some(viewport)
            && emitter
                .post("viewport", &viewport.payload(), Coalesce::Latest)
                .is_some()
        {
            self.last.set(Some(viewport));
        }
    }
}

fn localize(payload: &mut serde_json::Value, position: Point<Pixels>, handle: &gpui::ScrollHandle) {
    let local = position - handle.bounds().origin;
    payload["localX"] = f32::from(local.x).into();
    payload["localY"] = f32::from(local.y).into();
}

impl NativeWidget for ScrollViewWidget {
    fn props_type(&self) -> &str {
        r#"{ direction?: "vertical" | "horizontal" | "both"; scrollTop?: number; scrollLeft?: number; scrollNonce?: number; zoomGesture?: number; zoomScale?: number; zoomMin?: number; zoomMax?: number; zoomFits?: boolean }"#
    }

    fn accepts_children(&self) -> bool {
        true
    }

    fn doc(&self) -> Option<&str> {
        Some(
            "A scrolling area. With onZoom it magnifies its own content while the user pinches: each zoom event has the gesture and its scale so far, and the view answers by drawing at that scale with zoomGesture and zoomScale set to the ones it drew. zoomMin and zoomMax bound the scale from the current size, and zoomFits says the content is centered.",
        )
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        &[
            (
                "viewport",
                "{ scrollTop: number; scrollLeft: number; viewportWidth: number; viewportHeight: number; contentWidth: number; contentHeight: number; scaleFactor: number }",
            ),
            ("pinch", "PinchPayload & { localX: number; localY: number }"),
            (
                "zoom",
                "{ gesture: number; scale: number; localX: number; localY: number; phase: GesturePhase }",
            ),
            (
                "wheel",
                "ScrollPayload & { x: number; y: number; localX: number; localY: number; phase: GesturePhase }",
            ),
        ]
    }

    fn render(&self, mut cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
        let state = window.use_keyed_state(cx.id.clone(), app, |_, _| ScrollState::default());
        let memory = state.read(app);
        memory.scroll_to(
            cx.prop_f64("scrollNonce"),
            cx.prop_f64("scrollLeft"),
            cx.prop_f64("scrollTop"),
        );
        let handle = memory.handle.clone();
        let zoom = cx.emitter.listens("zoom").then(|| memory.zoom.clone());
        if zoom.is_none() {
            memory.zoom.forget();
        }
        let mut viewport = div().size_full().overflow_hidden();
        if cx.emitter.listens("viewport") {
            let emitter = cx.emitter.clone();
            let state = state.clone();
            viewport = viewport.on_children_prepainted(move |_, window, app| {
                state.read(app).report(window.scale_factor(), &emitter);
            });
        } else {
            memory.last.set(None);
        }
        if cx.emitter.listens("pinch") {
            let emitter = cx.emitter.clone();
            let handle = handle.clone();
            viewport = viewport.on_pinch(move |event, _, _| {
                let mut payload = pinch_payload(event);
                localize(&mut payload, event.position, &handle);
                emitter.emit("pinch", &payload);
            });
        }
        let mut children = std::mem::take(&mut cx.children);
        if let Some(zoom) = zoom {
            let answer = ZoomAnswer::new(cx.prop_f64("zoomGesture"), cx.prop_f64("zoomScale"));
            let pinched = zoom.drawn(answer).unwrap_or((Point::default(), 1.0));
            let fits = cx.props.get("zoomFits");
            let centered = fits.and_then(serde_json::Value::as_bool) == Some(true);
            let still = Rc::default();
            children = children
                .into_iter()
                .map(|child| {
                    magnified(child, &handle, pinched, centered, &still).into_any_element()
                })
                .collect();
            let limits = ZoomLimits::new(cx.prop_f64("zoomMin"), cx.prop_f64("zoomMax"));
            let emitter = cx.emitter.clone();
            let handle = handle.clone();
            viewport = viewport.on_pinch(move |event, _, app| {
                let at = event.position - handle.bounds().origin;
                let Some(gesture) = zoom.pinch(event.delta, event.phase, at, limits) else {
                    return;
                };
                let mode = if gesture.ended {
                    Coalesce::Never
                } else {
                    Coalesce::Latest
                };
                let heard = emitter
                    .post("zoom", &gesture.payload(event.phase), mode)
                    .is_some();
                state.update(app, |state, cx| {
                    if gesture.ended {
                        if heard {
                            state.give_up_unanswered(gesture, cx);
                        } else {
                            zoom.give_up(gesture);
                        }
                    }
                    cx.notify();
                });
            });
        }
        let direction = cx
            .props
            .get("direction")
            .and_then(serde_json::Value::as_str);
        let viewport = viewport.id(cx.id).track_scroll(&handle).children(children);
        let viewport = match direction {
            Some("horizontal") => viewport.overflow_x_scroll(),
            Some("both") => {
                let mut viewport = viewport.overflow_scroll();
                viewport.style().allow_concurrent_scroll = Some(true);
                viewport
            }
            _ => viewport.overflow_y_scroll(),
        };
        let mut root = div().relative().size_full().child(viewport);
        if let Some(style) = cx.style {
            root.style().refine(&style.base);
        }
        if cx.emitter.listens("wheel") {
            let emitter = cx.emitter;
            root = root.child(div().absolute().inset_0().on_scroll(move |event, _, app| {
                if event.modifiers.platform || event.modifiers.control {
                    app.stop_propagation();
                }
                let mut payload = scroll_payload(event);
                payload["x"] = f32::from(event.position.x).into();
                payload["y"] = f32::from(event.position.y).into();
                payload["phase"] = gesture_phase(event.touch_phase).into();
                localize(&mut payload, event.position, &handle);
                emitter.emit("wheel", &payload);
            }));
        }
        root.debug_selector(|| "shell-scroll-view".to_owned())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_nonce_is_edge_triggered_and_preserves_unspecified_axes() {
        let state = ScrollState::default();
        state.scroll_to(None, Some(10.0), Some(40.0));
        assert_eq!(state.handle.offset(), Point::default());
        state.scroll_to(Some(0.0), Some(24.0), Some(80.0));
        state.scroll_to(Some(0.0), Some(50.0), Some(30.0));
        assert_eq!(state.handle.offset(), point(px(-24.0), px(-80.0)));
        state.scroll_to(Some(1.0), None, Some(40.0));
        assert_eq!(state.handle.offset(), point(px(-24.0), px(-40.0)));
    }
}
