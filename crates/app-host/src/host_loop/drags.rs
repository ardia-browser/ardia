use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_void};
use std::os::fd::{FromRawFd, OwnedFd};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use gpui_platform::HostDragEvent;
use serde_json::{Value, json};

use super::{REGISTRY, TableLoop, id_of, ignore_reply, notice_watch_ended};

type Listener = (Weak<TableLoop>, Rc<dyn Fn(HostDragEvent)>);

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
    static RECEIVED: Cell<Option<i32>> = const { Cell::new(None) };
}

fn parse_drag(json: &str) -> Option<HostDragEvent> {
    let value: Value = serde_json::from_str(json).ok()?;
    let drag = u32::try_from(value.get("drag")?.as_u64()?).ok()?;
    let at = |key| value.get(key)?.as_f64().map(|at| at as f32);
    match value.get("event")?.as_str()? {
        "enter" => Some(HostDragEvent::Entered {
            drag,
            surface: value.get("surface")?.as_str()?.parse().ok()?,
            x: at("x")?,
            y: at("y")?,
            mime_types: value
                .get("mimeTypes")?
                .as_array()?
                .iter()
                .filter_map(|kind| kind.as_str().map(str::to_owned))
                .collect(),
        }),
        "motion" => Some(HostDragEvent::Moved {
            drag,
            x: at("x")?,
            y: at("y")?,
        }),
        "leave" => Some(HostDragEvent::Left { drag }),
        "drop" => Some(HostDragEvent::Dropped { drag }),
        _ => None,
    }
}

unsafe fn text(json: *const c_char) -> String {
    if json.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(json) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" fn drag_noticed(_context: *mut c_void, json: *const c_char) {
    let json = unsafe { text(json) };
    if notice_watch_ended(&json) {
        return;
    }
    let Some((table, listen)) = LISTENER.with_borrow(Clone::clone) else {
        return;
    };
    if let Some(event) = parse_drag(&json)
        && catch_unwind(AssertUnwindSafe(|| listen(event))).is_err()
    {
        log::error!("a GPUI drag notice panicked on the engine's loop");
    }
    if let Some(table) = table.upgrade() {
        table.call_host("wayland.watchDrags", "{}", 0, drag_noticed);
    }
}

unsafe extern "C" fn drag_received(_context: *mut c_void, json: *const c_char) {
    let fd = serde_json::from_str::<Value>(&unsafe { text(json) })
        .ok()
        .and_then(|reply| i32::try_from(reply.get("fd")?.as_i64()?).ok());
    RECEIVED.set(fd);
}

unsafe extern "C" fn file_drag_ended(context: *mut c_void, json: *const c_char) {
    let id = id_of(context);
    let ended = REGISTRY.with_borrow_mut(|registry| registry.file_drags.remove(&id));
    if let Some(ended) = ended
        && !notice_watch_ended(&unsafe { text(json) })
        && catch_unwind(AssertUnwindSafe(ended)).is_err()
    {
        log::error!("a GPUI file drag ending panicked on the engine's loop");
    }
}

fn parse_tab_drop(json: &str) -> Option<(u64, f32, f32)> {
    let value: Value = serde_json::from_str(json).ok()?;
    if value.get("error").is_some() {
        return None;
    }
    let surface = value.get("surface")?.as_str()?.parse().ok()?;
    let x = value.get("x")?.as_f64()? as f32;
    let y = value.get("y")?.as_f64()? as f32;
    (x.is_finite() && y.is_finite()).then_some((surface, x, y))
}

pub(super) unsafe extern "C" fn tab_dropped(_context: *mut c_void, json: *const c_char) {
    let drag = REGISTRY.with_borrow_mut(|registry| registry.tab_drag.take());
    let Some(drag) = drag else { return };
    if !json.is_null()
        && let Ok(json) = unsafe { CStr::from_ptr(json) }.to_str()
        && let Some((surface, x, y)) = parse_tab_drop(json)
        && catch_unwind(AssertUnwindSafe(|| (drag.drop)(surface, x, y))).is_err()
    {
        log::error!("a GPUI tab drop panicked on the engine's loop");
    }
}

pub(super) fn stop() {
    drop(LISTENER.take());
    drop(REGISTRY.with_borrow_mut(|registry| std::mem::take(&mut registry.file_drags)));
}

impl TableLoop {
    pub(super) fn watch_shared_drags(&self, listen: Box<dyn Fn(HostDragEvent)>) {
        if self.wayland_display.is_none() {
            return;
        }
        LISTENER.set(Some((self.this.borrow().clone(), listen.into())));
        self.call_host("wayland.watchDrags", "{}", 0, drag_noticed);
    }

    pub(super) fn answer_shared_drag(&self, drag: u32, mime: Option<&str>) {
        let args = json!({ "drag": drag, "mime": mime.unwrap_or_default() });
        self.call_host("wayland.answerDrag", &args.to_string(), 0, ignore_reply);
    }

    pub(super) fn receive_shared_drag(&self, drag: u32, mime: &str) -> Option<OwnedFd> {
        let args = json!({ "drag": drag, "mime": mime });
        RECEIVED.set(None);
        self.call_host("wayland.receiveDrag", &args.to_string(), 0, drag_received);
        RECEIVED
            .take()
            .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub(super) fn end_shared_drag(&self, drag: u32, finished: bool) {
        let args = json!({ "drag": drag, "finish": finished });
        self.call_host("wayland.endDrag", &args.to_string(), 0, ignore_reply);
    }

    pub(super) fn start_shared_file_drag(
        &self,
        origin: u64,
        serial: u32,
        uri_list: &str,
        ended: Box<dyn FnOnce()>,
    ) -> bool {
        if self.wayland_display.is_none() {
            return false;
        }
        let id = REGISTRY.with_borrow_mut(|registry| {
            let id = registry.mint();
            registry.file_drags.insert(id, ended);
            id
        });
        let args = json!({
            "origin": origin.to_string(),
            "serial": serial.to_string(),
            "uriList": uri_list,
        });
        let asked = self.call_host_for(
            id,
            "wayland.dragFiles",
            &args.to_string(),
            0,
            file_drag_ended,
        );
        if !asked {
            REGISTRY.with_borrow_mut(|registry| registry.file_drags.remove(&id));
        }
        REGISTRY.with_borrow(|registry| registry.file_drags.contains_key(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_or_invalid_drag_is_never_a_desktop_drop() {
        for reply in [
            r#"{"error":"no reply"}"#,
            r#"{"surface":"0","x":0,"y":0,"error":"cancelled"}"#,
            r#"{"surface":"0","x":1e100,"y":0}"#,
            r#"{"surface":"0"}"#,
            r#"{"x":1,"y":2}"#,
        ] {
            assert_eq!(parse_tab_drop(reply), None);
        }
        assert_eq!(
            parse_tab_drop(r#"{"surface":"0","x":0,"y":0}"#),
            Some((0, 0., 0.))
        );
        assert_eq!(
            parse_tab_drop(r#"{"surface":"9999999999999999","x":-0.25,"y":123.5}"#),
            Some((9999999999999999, -0.25, 123.5))
        );
    }

    #[test]
    fn a_shared_drag_notice_names_its_drag_and_what_happened() {
        assert_eq!(
            parse_drag(
                r#"{"drag":2,"event":"enter","surface":"7","x":1.5,"y":2,"mimeTypes":["text/uri-list"]}"#
            ),
            Some(HostDragEvent::Entered {
                drag: 2,
                surface: 7,
                x: 1.5,
                y: 2.,
                mime_types: vec!["text/uri-list".to_owned()],
            })
        );
        assert_eq!(
            parse_drag(r#"{"drag":2,"event":"motion","x":3,"y":4}"#),
            Some(HostDragEvent::Moved {
                drag: 2,
                x: 3.,
                y: 4.
            })
        );
        assert_eq!(
            parse_drag(r#"{"drag":2,"event":"drop"}"#),
            Some(HostDragEvent::Dropped { drag: 2 })
        );
        assert_eq!(parse_drag(r#"{"error":"unknown verb"}"#), None);
    }
}
