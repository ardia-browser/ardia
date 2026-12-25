use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, ExternalItems, ExternalPaths, Hitbox,
    HitboxBehavior, Pixels, Point, Window, div, point, prelude::*, px,
};
use serde_json::json;

use crate::live_zoom::{ANSWER_TIMEOUT, LiveZoom, ZoomAnswer, ZoomGesture, ZoomLimits, magnified};
use crate::materialize::{gesture_phase, pinch_payload, scroll_payload};
use crate::wheel::{keep_scroll, keeps_wheel};
use crate::{Coalesce, NativeWidget, WidgetContext, WidgetEmitter};

pub const MAX_DROPPED_FILES: usize = 64;
pub const MAX_DROPPED_PATH_BYTES: usize = 4096;
const MAX_EXTENSION_BYTES: usize = 16;

#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollViewWidget {
    pub takes_files: bool,
}

pub fn dropped_file_paths(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .take(MAX_DROPPED_FILES)
        .filter(|path| path.is_absolute())
        .filter_map(|path| path.to_str())
        .filter(|path| path.len() <= MAX_DROPPED_PATH_BYTES && !path.contains(char::is_control))
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.is_file()))
        .map(str::to_owned)
        .collect()
}

pub fn dragged_extensions(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .take(MAX_DROPPED_FILES)
        .map(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .filter(|extension| {
                    extension.len() <= MAX_EXTENSION_BYTES
                        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
                .map(str::to_ascii_lowercase)
                .unwrap_or_default()
        })
        .collect()
}

#[derive(Clone)]
struct FileDrops {
    emitter: WidgetEmitter,
    latest: Rc<RefCell<Option<WidgetEmitter>>>,
    area: Rc<RefCell<Option<Hitbox>>>,
    over: Rc<Cell<bool>>,
    handle: gpui::ScrollHandle,
}

impl FileDrops {
    fn moved(&self, position: Point<Pixels>, window: &Window, paths: &[PathBuf]) {
        let area = self.area.borrow();
        if paths.is_empty()
            || !area
                .as_ref()
                .is_some_and(|area| area.is_hovered_at(position, window))
        {
            self.left();
            return;
        }
        self.over.set(true);
        let mut payload = json!({
            "phase": "over",
            "count": paths.len(),
            "extensions": dragged_extensions(paths),
        });
        localize(&mut payload, position, &self.handle);
        self.emitter.post("fileDrag", &payload, Coalesce::Latest);
    }

    fn hover_area(self) -> impl IntoElement {
        gpui::canvas(
            move |bounds, window, _| {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                self.area.replace(Some(hitbox));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn left(&self) {
        if self.over.replace(false) {
            self.emitter.emit("fileDrag", &drag_left());
        }
    }

    fn dropped(&self, paths: &[PathBuf], window: &mut Window, app: &mut App) {
        self.over.set(false);
        let mut payload = json!({});
        localize(&mut payload, window.mouse_position(), &self.handle);
        let paths: Vec<PathBuf> = paths.iter().take(MAX_DROPPED_FILES).cloned().collect();
        let latest = Rc::clone(&self.latest);
        window
            .spawn(app, async move |cx| {
                let files = cx
                    .background_executor()
                    .spawn(async move { dropped_file_paths(&paths) })
                    .await;
                payload["paths"] = files.into();
                if let Some(emitter) = latest.borrow().as_ref() {
                    emitter.emit("fileDrop", &payload);
                }
            })
            .detach();
    }
}

fn drag_left() -> serde_json::Value {
    json!({ "phase": "left", "count": 0, "extensions": [], "localX": 0, "localY": 0 })
}

fn takes_file_drops<E: InteractiveElement>(element: E, drops: FileDrops) -> E {
    let paths_over = drops.clone();
    let items_over = drops.clone();
    let paths_dropped = drops.clone();
    let items_dropped = drops.clone();
    element
        .on_drag_move(move |event: &DragMoveEvent<ExternalPaths>, window, app| {
            paths_over.moved(event.event.position, window, event.drag(app).paths());
        })
        .on_drag_move(move |event: &DragMoveEvent<ExternalItems>, window, app| {
            items_over.moved(event.event.position, window, event.drag(app).paths());
        })
        .on_file_drop_exit(move |_, _, _| drops.left())
        .can_drop(|value, _, _| {
            value.is::<ExternalPaths>()
                || value
                    .downcast_ref::<ExternalItems>()
                    .is_some_and(|items| !items.paths().is_empty())
        })
        .on_drop(move |files: &ExternalPaths, window, app| {
            paths_dropped.dropped(files.paths(), window, app);
        })
        .on_drop(move |items: &ExternalItems, window, app| {
            items_dropped.dropped(items.paths(), window, app);
        })
}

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
    files_over: Rc<Cell<bool>>,
    files_area: Rc<RefCell<Option<Hitbox>>>,
    files_to: Rc<RefCell<Option<WidgetEmitter>>>,
    zoom: Rc<LiveZoom>,
}

impl ScrollState {
    fn leave_drag(&self, emitter: &WidgetEmitter) {
        if self.files_over.replace(false) {
            emitter.emit("fileDrag", &drag_left());
        }
    }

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
            "A scrolling area. With onZoom it magnifies its own content while the user pinches: each zoom event has the gesture and its scale so far, and the view answers by drawing at that scale with zoomGesture and zoomScale set to the ones it drew. zoomMin and zoomMax bound the scale from the current size, and zoomFits says the content is centered. For a plugin with the fs capability, fileDrag reports how many files the user is holding over it and their extensions, and fileDrop the paths once they let go.",
        )
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        const EVENTS: &[(&str, &str)] = &[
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
            (
                "fileDrag",
                "{ phase: \"over\" | \"left\"; localX: number; localY: number; count: number; extensions: string[] }",
            ),
            (
                "fileDrop",
                "{ paths: string[]; localX: number; localY: number }",
            ),
        ];
        if self.takes_files {
            EVENTS
        } else {
            &EVENTS[..EVENTS.len() - 2]
        }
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
        let drops = (self.takes_files && cx.emitter.listens("fileDrop")).then(|| FileDrops {
            emitter: cx.emitter.clone(),
            latest: memory.files_to.clone(),
            area: memory.files_area.clone(),
            over: memory.files_over.clone(),
            handle: handle.clone(),
        });
        if drops.is_none() {
            memory.leave_drag(&cx.emitter);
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
        if let Some(drops) = &drops {
            drops.latest.replace(Some(drops.emitter.clone()));
            root = takes_file_drops(root, drops.clone());
        }
        if let Some(style) = cx.style {
            root.style().refine(&style.base);
        }
        root = keep_scroll(root, cx.style);
        let (across, down) = (
            matches!(direction, Some("horizontal" | "both")),
            direction != Some("horizontal"),
        );
        let area = handle.clone();
        root = root.on_scroll(move |event, window, _| {
            let delta = event.delta.pixel_delta(window.line_height());
            if keeps_wheel(delta, area.max_offset(), across, down) {
                window.take_scroll();
            }
        });
        if cx.emitter.listens("wheel") {
            let emitter = cx.emitter;
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .on_scroll(move |event, window, app| {
                        if window.scroll_is_taken() {
                            return;
                        }
                        if event.modifiers.platform || event.modifiers.control {
                            app.stop_propagation();
                        }
                        let mut payload = scroll_payload(event);
                        payload["x"] = f32::from(event.position.x).into();
                        payload["y"] = f32::from(event.position.y).into();
                        payload["phase"] = gesture_phase(event.touch_phase).into();
                        localize(&mut payload, event.position, &handle);
                        emitter.emit("wheel", &payload);
                    }),
            );
        }
        if let Some(drops) = drops {
            root = root.child(drops.hover_area());
        }
        root.debug_selector(|| "shell-scroll-view".to_owned())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_hands_over_only_real_files_and_a_drag_only_their_kinds() {
        let dir = std::env::temp_dir().join(format!("ardia-shell-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("Photo 1.JPG");
        std::fs::write(&photo, b"x").unwrap();
        let hostile = [
            photo.clone(),
            dir.clone(),
            dir.join("gone.pdf"),
            PathBuf::from("relative.pdf"),
            PathBuf::from("/tmp/new\nline.pdf"),
            PathBuf::from(format!("/{}", "a".repeat(MAX_DROPPED_PATH_BYTES))),
            PathBuf::new(),
        ];
        assert_eq!(
            dropped_file_paths(&hostile),
            vec![photo.to_str().unwrap().to_owned()]
        );
        assert_eq!(
            dropped_file_paths(&vec![photo.clone(); 200]).len(),
            MAX_DROPPED_FILES
        );
        let kinds = dragged_extensions(&[
            photo,
            PathBuf::from("/x/secret name"),
            PathBuf::from("/x/a.<script>"),
        ]);
        assert_eq!(kinds, vec!["jpg".to_owned(), String::new(), String::new()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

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
