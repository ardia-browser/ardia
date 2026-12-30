use std::{cell::RefMut, rc::Rc};

use anyhow::Context as _;
use filedescriptor::FileDescriptor;
use gpui::{FileDropEvent, Pixels, PlatformInput, Point, point, px};
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};

use super::{
    FileDragDataOffer, WaylandClientState, WaylandClientStatePtr, WaylandWindowStatePtr,
    ask_drag_window, enter_file_drag, receive_drop, tab_target,
};
use crate::{
    fast::composition::wayland::touch_target,
    linux::{HostDragEvent, HostLoop, external_drop::DropReader, wayland::serial::SerialKind},
};

fn drag_target(
    state: &mut RefMut<WaylandClientState>,
    surface: usize,
    position: Point<Pixels>,
) -> Option<(WaylandWindowStatePtr, Point<Pixels>)> {
    tab_target(state, surface, position).or_else(|| {
        let id = state.fast_composition_input_surfaces.id_at(surface)?;
        touch_target(state, &id, position)
    })
}

#[derive(Clone)]
pub(super) enum DragOffer {
    Wayland(WlDataOffer, Connection),
    Host(Rc<dyn HostLoop>, u32),
}

impl FileDragDataOffer for DragOffer {
    fn accept(&self, serial: u32, kind: Option<&str>) {
        match self {
            Self::Wayland(offer, _) => FileDragDataOffer::accept(offer, serial, kind),
            Self::Host(host, drag) => host.answer_drag(*drag, kind),
        }
    }

    fn finish(&self) {
        match self {
            Self::Wayland(offer, _) => offer.finish(),
            Self::Host(host, drag) => host.end_drag(*drag, true),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Wayland(offer, _) => offer.destroy(),
            Self::Host(host, drag) => host.end_drag(*drag, false),
        }
    }
}

impl DragOffer {
    pub(super) fn receive(&self, kind: &str) -> anyhow::Result<FileDescriptor> {
        match self {
            Self::Wayland(offer, connection) => receive_drop(offer, kind, connection),
            Self::Host(host, drag) => host
                .receive_drag(*drag, kind)
                .map(FileDescriptor::new)
                .context("the engine wouldn't hand over the drag's data"),
        }
    }
}

impl WaylandClientStatePtr {
    pub(super) fn host_drag_listener(&self) -> Box<dyn Fn(HostDragEvent)> {
        let client = self.clone();
        Box::new(move |event| client.host_drag(event))
    }

    fn host_drag(&self, event: HostDragEvent) {
        let Some(client) = self.0.upgrade() else {
            return;
        };
        let mut state = client.borrow_mut();
        let current = state.host_drag;
        let offset = |drag| {
            current
                .filter(|(id, _)| *id == drag)
                .map(|(_, offset)| offset)
        };
        match event {
            HostDragEvent::Entered {
                drag,
                surface,
                x,
                y,
                mime_types,
            } => {
                state.host_drag = None;
                let Some(host) = state.host.as_ref().map(|host| host.host.clone()) else {
                    return;
                };
                let local = point(px(x), px(y));
                let Some((window, position)) = drag_target(&mut state, surface as usize, local)
                else {
                    return;
                };
                state.host_drag = Some((drag, position - local));
                let offered = mime_types.iter().map(String::as_str).collect::<Vec<_>>();
                let reader = DropReader::new(&offered);
                let offer = DragOffer::Host(host, drag);
                enter_file_drag(self, state, offer, reader, window, position, 0);
            }
            HostDragEvent::Moved { drag, x, y } => {
                let Some(offset) = offset(drag) else { return };
                let Some((window, input)) = state.drag.handle_motion(point(px(x), px(y)) + offset)
                else {
                    return;
                };
                drop(state);
                ask_drag_window(&client, &window, input);
            }
            HostDragEvent::Left { drag } => {
                if offset(drag).is_none() {
                    return;
                }
                let left = state.drag.handle_leave();
                drop(state);
                if let Some((window, input)) = left {
                    window.handle_input(input);
                }
            }
            HostDragEvent::Dropped { drag } => {
                if offset(drag).is_none() {
                    if let Some(host) = &state.host {
                        host.host.end_drag(drag, false);
                    }
                    return;
                }
                let dropped = state.drag.handle_drop();
                let reading = state.drag.reading;
                drop(state);
                if let Some((window, input)) = dropped {
                    ask_drag_window(&client, &window, input);
                } else if !reading && let Some(host) = client.borrow().host.as_ref() {
                    host.host.end_drag(drag, false);
                }
            }
        }
    }
}

pub(super) fn start_file_drag(
    state: RefMut<WaylandClientState>,
    window: WaylandWindowStatePtr,
    uri_list: &str,
) -> bool {
    let Some(host) = state.host.as_ref().map(|host| host.host.clone()) else {
        return false;
    };
    let Some(origin) = state.fast_composition_input_surfaces.focused.clone() else {
        return false;
    };
    let serial = state.serial_tracker.get(SerialKind::MousePress).as_raw();
    drop(state);
    host.start_file_drag(
        origin.as_ptr() as usize as u64,
        serial,
        uri_list,
        Box::new(move || {
            window.handle_input(PlatformInput::FileDrop(FileDropEvent::Ended));
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, os::fd::RawFd, time::Duration};

    use super::*;
    use crate::linux::{
        FdInterest, HostWatch, external_drop::DroppedPayload, wayland::client::DragState,
    };

    #[derive(Default)]
    struct Engine(RefCell<Vec<String>>);

    impl HostLoop for Engine {
        fn watch_fd(
            &self,
            _: RawFd,
            _: FdInterest,
            _: Box<dyn FnMut()>,
        ) -> anyhow::Result<HostWatch> {
            anyhow::bail!("this engine watches nothing")
        }
        fn unwatch(&self, _: HostWatch) {}
        fn post_task(&self, _: Duration, _: Box<dyn FnOnce()>) {}
        fn request_quit(&self) {}
        fn answer_drag(&self, drag: u32, mime: Option<&str>) {
            self.0.borrow_mut().push(format!("answer {drag} {mime:?}"));
        }
        fn end_drag(&self, drag: u32, finished: bool) {
            self.0.borrow_mut().push(format!("end {drag} {finished}"));
        }
    }

    fn dropped(accepted_by_a_view: bool, taken_at_the_drop: bool) -> Vec<String> {
        let engine = Rc::new(Engine::default());
        let mut drag = DragState::<DragOffer, &str> {
            data_offer: None,
            window: None,
            position: point(px(0.), px(0.)),
            uri_read_generation: 0,
            reading: false,
            dropped: false,
            kind: None,
            accepted: false,
            settling: None,
        };
        let offer = DragOffer::Host(engine.clone(), 1);
        let (read, _) = drag.handle_enter(point(px(1.), px(2.)), offer);
        drag.wants(0, Some("text/uri-list"));
        drag.complete_uri_read(
            read,
            "sidebar",
            Some(DroppedPayload::Paths(Default::default())),
        );
        drag.answer(0, accepted_by_a_view);
        assert!(drag.handle_drop().is_some());
        drag.settle(taken_at_the_drop);
        engine.0.take()
    }

    #[test]
    fn a_shared_drag_is_finished_only_when_a_view_takes_the_drop() {
        let wanted = r#"answer 1 Some("text/uri-list")"#;
        assert_eq!(dropped(true, true), [wanted, "end 1 true", "end 1 false"]);
        assert_eq!(dropped(true, false), [wanted, "end 1 false"]);
        assert_eq!(
            dropped(false, false),
            [wanted, "answer 1 None", "end 1 false"]
        );
    }
}
