use std::{rc::Rc, time::Duration};

use gpui::{ExternalDragPayload, ExternalPaths, FileDropEvent, PlatformInput, point, px};
use gpui_util::ResultExt as _;
use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        sync, xinput,
        xproto::{
            self, AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask,
            Grab, GrabMode, KeyButMask, ModMask, NotifyMode, PropMode, SelectionNotifyEvent,
            SelectionRequestEvent, WindowClass,
        },
    },
    wrapper::ConnectionExt as _,
    xcb_ffi::XCBConnection,
};
use xkbcommon::xkb::Keysym;

use super::{
    X11Client, X11ClientState, X11ClientStatePtr, X11WindowStatePtr, XcbAtoms, check_reply,
    file_drag::{
        App, FileDrag, LAST_WORD_AFTER, Message, Outside, Over, PointerAt, Target, drag_asked_for,
    },
    get_reply, xcb_flush,
};
use crate::{fast::composition::x11::pointer_window, linux::file_uri_list};

const XDND_VERSION: u32 = 5;
const OLDEST_XDND_VERSION: u32 = 3;
const LEFT_BUTTON: u32 = 1;

pub(super) type DragSource = FileDrag<Wire>;

pub(super) struct Wire {
    client: X11ClientStatePtr,
    xcb: Rc<XCBConnection>,
    atoms: XcbAtoms,
    source: xproto::Window,
    x_window: xproto::Window,
    uri_list: Vec<u8>,
}

fn roots(xcb: &XCBConnection) -> impl Iterator<Item = xproto::Window> {
    xcb.setup().roots.iter().map(|screen| screen.root)
}

fn grab_escape(state: &X11ClientState) {
    let xcb = &state.xcb_connection;
    let keymap = state.xkb.get_keymap();
    let (caps, num, mode) = (ModMask::LOCK, ModMask::M2, GrabMode::ASYNC);
    let mut grabs = Vec::new();
    for code in 8..=xproto::Keycode::MAX {
        let key = u32::from(code).into();
        let symbols = keymap.key_get_syms_by_level(key, state.xkb.key_get_layout(key), 0);
        if symbols.contains(&Keysym::Escape) {
            for root in roots(xcb) {
                for locks in [ModMask::default(), caps, num, caps | num] {
                    grabs.push(xcb.grab_key(false, root, locks, code, mode, mode));
                }
            }
        }
    }
    for grab in grabs {
        let refused = || "X11: another program keeps Escape, so it may not cancel this drag";
        check_reply(refused, grab).warn_on_err();
    }
}

impl Outside for Wire {
    fn under(&self, at: PointerAt) -> Over {
        let Some(client) = self.client.get_client() else {
            return Over::Nothing;
        };
        let translated = |window| {
            let cookie = self.xcb.translate_coordinates(at.root, window, at.x, at.y);
            get_reply(|| "X11: finding the window under a drag failed", cookie)
        };
        let mut own = None;
        let mut window = at.root;
        while let Ok(reply) = translated(window)
            && reply.child != x11rb::NONE
        {
            window = reply.child;
            if let Some(found) = client.get_window(window).or_else(|| pointer_window(window)) {
                own = Some(found);
            } else if let Some(target) = self.target(window) {
                let earlier = &mut client.0.borrow_mut().drags;
                earlier.iter_mut().for_each(|drag| drag.make_way_in(window));
                return Over::Other(target);
            }
        }
        if let Some(own) = own
            && let Ok(reply) = translated(own.x_window)
        {
            let scale = client.0.borrow().scale_factor;
            let [x, y] = [reply.dst_x, reply.dst_y].map(|value| px(f32::from(value) / scale));
            return Over::Own(own.x_window, point(x, y));
        }
        Over::Nothing
    }

    fn app(&self, window: xproto::Window) -> App {
        let (client, mask) = (window, ClientIdMask::LOCAL_CLIENT_PID);
        let asked = [ClientIdSpec { client, mask }];
        let cookie = self.xcb.res_query_client_ids(&asked);
        let reply = get_reply(|| "X11: finding a window's app failed", cookie).ok();
        App {
            ids: window & !self.xcb.setup().resource_id_mask,
            process: reply.and_then(|reply| reply.ids.first()?.value.first().copied()),
        }
    }

    fn exists(&self, window: xproto::Window) -> bool {
        let cookie = self.xcb.get_window_attributes(window);
        get_reply(|| "X11: a drop's window is gone", cookie).is_ok()
    }

    fn takes_the_selection(&self, at: xproto::Timestamp) -> bool {
        let (source, selection) = (self.source, self.atoms.XdndSelection);
        let taken = self.xcb.set_selection_owner(source, selection, at);
        check_reply(|| "X11: taking the drag selection failed", taken).log_err();
        self.selection_owner() == Some(source)
    }

    fn owns_the_selection(&self) -> bool {
        let ours = self.xcb.setup();
        let is_ours = |owner| owner & !ours.resource_id_mask == ours.resource_id_base;
        self.selection_owner().is_some_and(is_ours)
    }

    fn nobody_owns_the_selection(&self) -> bool {
        self.selection_owner() == Some(x11rb::NONE)
    }

    fn next_time(&self) -> Option<xproto::Timestamp> {
        let failed = || "X11: asking for the server's time failed";
        let listed = get_reply(failed, sync::list_system_counters(&self.xcb)).log_err()?;
        let mut counters = listed.counters.iter();
        let clock = counters.find(|counter| counter.name == b"SERVERTIME")?;
        let time = || {
            let cookie = sync::query_counter(&self.xcb, clock.counter);
            Some(get_reply(failed, cookie).log_err()?.counter_value.lo)
        };
        let now = time()?;
        std::iter::repeat_with(time).find(|time| *time != Some(now))?
    }

    fn send(&self, target: Target, message: Message) {
        let atoms = &self.atoms;
        let (kind, [a, b, c, d]) = match message {
            Message::Enter => (
                atoms.XdndEnter,
                [target.version << 24, atoms.TextUriList, 0, 0],
            ),
            Message::Position(at) => (
                atoms.XdndPosition,
                [0, at.packed(), at.time, atoms.XdndActionCopy],
            ),
            Message::Leave => (atoms.XdndLeave, [0; 4]),
            Message::Drop(time) => (atoms.XdndDrop, [0, time, 0, 0]),
        };
        let message = ClientMessageEvent::new(32, target.window, kind, [self.source, a, b, c, d]);
        self.xcb
            .send_event(false, target.deliver_to, EventMask::NO_EVENT, message)
            .log_err();
        xcb_flush(&self.xcb);
    }

    fn tell(&self, window: xproto::Window, event: FileDropEvent) {
        let client = self.client.get_client();
        if let Some(window) = client.and_then(|client| client.get_window(window)) {
            window.handle_input(PlatformInput::FileDrop(event));
        }
    }

    fn free_escape(&self) {
        for root in roots(&self.xcb) {
            self.xcb.ungrab_key(Grab::ANY, root, ModMask::ANY).log_err();
        }
        xcb_flush(&self.xcb);
    }
}

impl Wire {
    fn selection_owner(&self) -> Option<xproto::Window> {
        let cookie = self.xcb.get_selection_owner(self.atoms.XdndSelection);
        let reply = get_reply(|| "X11: finding the drag selection's owner failed", cookie);
        reply.ok().map(|reply| reply.owner)
    }

    fn number(&self, window: xproto::Window, property: xproto::Atom) -> Option<u32> {
        let cookie = self
            .xcb
            .get_property(false, window, property, AtomEnum::ANY, 0, 1);
        let reply = get_reply(|| "X11: reading a drag property failed", cookie).ok()?;
        reply.value32()?.next()
    }

    fn target(&self, window: xproto::Window) -> Option<Target> {
        let deliver_to = self
            .number(window, self.atoms.XdndProxy)
            .filter(|&proxy| self.number(proxy, self.atoms.XdndProxy) == Some(proxy))
            .unwrap_or(window);
        let version = self.number(deliver_to, self.atoms.XdndAware)?;
        (version >= OLDEST_XDND_VERSION).then(|| Target {
            window,
            deliver_to,
            version: version.min(XDND_VERSION),
            ..Target::default()
        })
    }

    fn button_is_held(&self) -> bool {
        let cookie = self.xcb.query_pointer(self.source);
        get_reply(|| "X11: asking for the pointer's buttons failed", cookie)
            .is_ok_and(|pointer| pointer.mask.contains(KeyButMask::BUTTON1))
    }
}

fn answer_request(state: &X11ClientState, request: &SelectionRequestEvent) {
    let property = match request.property {
        x11rb::NONE => request.target,
        property => property,
    };
    let (xcb, atoms) = (&state.xcb_connection, &state.atoms);
    let (mode, to) = (PropMode::REPLACE, request.requestor);
    let asks_for_itself = state.windows.contains_key(&to);
    let asked_for = drag_asked_for(&state.drags, request.time, to).filter(|_| !asks_for_itself);
    let written = asked_for.is_some_and(|drag| {
        let write = if request.target == atoms.TextUriList {
            let files = &drag.outside.uri_list;
            xcb.change_property8(mode, to, property, atoms.TextUriList, files)
        } else if request.target == atoms.TARGETS {
            let offered = [atoms.TARGETS, atoms.TextUriList];
            xcb.change_property32(mode, to, property, AtomEnum::ATOM, &offered)
        } else {
            return false;
        };
        check_reply(|| "X11: handing over the dragged files failed", write)
            .log_err()
            .is_some()
    });
    let answer = SelectionNotifyEvent {
        response_type: xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: request.time,
        requestor: to,
        selection: request.selection,
        target: request.target,
        property: if written { property } else { x11rb::NONE },
    };
    xcb.send_event(false, to, EventMask::NO_EVENT, answer)
        .log_err();
    xcb_flush(xcb);
}

fn create_source(state: &X11ClientState, root: xproto::Window) -> anyhow::Result<xproto::Window> {
    let xcb = &state.xcb_connection;
    let source = xcb.generate_id()?;
    let kind = WindowClass::INPUT_ONLY;
    let unmanaged = CreateWindowAux::new().override_redirect(1);
    let created = xcb.create_window(0, source, root, -1, -1, 1, 1, 0, kind, 0, &unmanaged);
    check_reply(|| "X11: creating a drag's window failed", created)?;
    Ok(source)
}

impl X11ClientState {
    pub(super) fn end_drag_from(&self, x_window: xproto::Window) {
        let last = self.drags.last().map(|drag| &drag.outside);
        if let Some(drag) = last.filter(|drag| drag.x_window == x_window) {
            self.later(drag.source, Duration::ZERO, DragSource::lost_its_button);
        }
    }

    fn later(
        &self,
        source: xproto::Window,
        wait: Duration,
        act: impl FnOnce(&mut DragSource) + 'static,
    ) {
        let (client, common) = (self.this.clone(), self.common.borrow());
        let timer = common.background_executor.timer(wait);
        let acts = async move {
            timer.await;
            if let Some(client) = client.get_client() {
                client.with_drag(source, act);
            }
        };
        common.foreground_executor.spawn(acts).detach();
    }
}

impl X11Client {
    pub(super) fn start_external_drag(
        &self,
        window: &X11WindowStatePtr,
        payload: &ExternalDragPayload,
    ) -> bool {
        let ExternalDragPayload::Files(files) = payload else {
            return false;
        };
        let uri_list = file_uri_list(files).into_bytes();
        if uri_list.is_empty() {
            return false;
        }
        let root = window.state.borrow().x_root_window;
        let mut state = self.0.borrow_mut();
        let Some(source) = create_source(&state, root).log_err() else {
            return false;
        };
        let paths = files.entries().iter().map(|(path, _)| path.clone());
        let wire = Wire {
            client: state.this.clone(),
            xcb: state.xcb_connection.clone(),
            atoms: state.atoms,
            source,
            x_window: window.x_window,
            uri_list,
        };
        let paths = ExternalPaths(paths.collect());
        let (gesture, last) = (state.pointer_time, state.drags.last());
        let Some(drag) = DragSource::new(wire, window.x_window, paths, gesture, last) else {
            log::warn!("X11: a drag didn't get the drag selection, so it doesn't start");
            state.xcb_connection.destroy_window(source).log_err();
            xcb_flush(&state.xcb_connection);
            return false;
        };
        state.drags.push(drag);
        if let Some(xdnd) = &mut state.xdnd_state {
            xdnd.window_knows(false);
        }
        grab_escape(&state);
        let (client, common) = (state.this.clone(), state.common.borrow());
        let background = common.background_executor.clone();
        let checks = async move {
            while let Some(client) = client.get_client()
                && let Some(wait) = client.check_external_drag(source)
            {
                drop(client);
                background.timer(wait).await;
            }
        };
        common.foreground_executor.spawn(checks).detach();
        true
    }

    fn with_drag<R>(
        &self,
        source: xproto::Window,
        act: impl FnOnce(&mut DragSource) -> R,
    ) -> Option<R> {
        let mut state = self.0.borrow_mut();
        let index = state
            .drags
            .iter()
            .position(|drag| drag.outside.source == source)?;
        let mut drag = state.drags.remove(index);
        drop(state);
        let result = act(&mut drag);
        let drags = &mut self.0.borrow_mut().drags;
        drags.insert(index.min(drags.len()), drag);
        Some(result)
    }

    fn with_held_drag<R>(&self, act: impl FnOnce(&mut DragSource) -> R) -> Option<R> {
        let state = self.0.borrow();
        let held = state.drags.last().filter(|drag| drag.is_held())?;
        let source = held.outside.source;
        drop(state);
        self.with_drag(source, act)
    }

    pub(super) fn external_drag_takes(&self, event: &Event) -> bool {
        let atoms = self.0.borrow().atoms;
        match event {
            Event::SelectionRequest(request) if request.selection == atoms.XdndSelection => {
                answer_request(&self.0.borrow(), request);
                true
            }
            Event::SelectionClear(lost) if lost.selection == atoms.XdndSelection => {
                let drags = &mut self.0.borrow_mut().drags;
                let is_newer = |drag: &&mut DragSource| drag.outside.source != lost.owner;
                let lost_it = drags.iter_mut().rev().skip_while(is_newer);
                if event.server_generated() {
                    lost_it.for_each(|drag| drag.lost_the_selection(lost.time));
                }
                true
            }
            Event::ClientMessage(message) if message.type_ == atoms.XdndStatus => {
                let [from, flags, _, _, action] = message.data.as_data32();
                let copies = [atoms.XdndActionCopy, atoms.XdndActionPrivate].contains(&action);
                let accepts = flags & 1 != 0 && copies;
                let answered = self.with_drag(message.window, |drag| drag.answered(from, accepts));
                if let Some(answered) = answered.flatten() {
                    let decide = move |drag: &mut DragSource| drag.takes_the_last_word(answered);
                    let state = self.0.borrow();
                    state.later(message.window, LAST_WORD_AFTER, decide);
                }
                true
            }
            Event::ClientMessage(message) if message.type_ == atoms.XdndFinished => {
                let [from, ..] = message.data.as_data32();
                self.with_drag(message.window, |drag| drag.finished(from));
                true
            }
            Event::KeyPress(key) | Event::KeyRelease(key) => {
                let grabbed = roots(&self.0.borrow().xcb_connection).any(|root| root == key.event);
                if grabbed && matches!(event, Event::KeyPress(_)) {
                    self.with_held_drag(DragSource::cancel);
                } else if grabbed {
                    let release = xinput::RawKeyReleaseEvent {
                        detail: key.detail.into(),
                        sequence: key.sequence,
                        ..Default::default()
                    };
                    let state = &mut *self.0.borrow_mut();
                    let (keys, xcb) = (&mut state.fast_key_repeats, &state.xcb_connection);
                    keys.raw_released(&release, xcb).log_err();
                }
                grabbed
            }
            Event::FocusOut(focus) if focus.mode == NotifyMode::GRAB => {
                self.external_drag_has_the_pointer()
            }
            Event::XinputButtonPress(at) | Event::XinputMotion(at) => {
                let has_moved = matches!(event, Event::XinputMotion(_));
                let state = &mut *self.0.borrow_mut();
                state.pointer_at = has_moved.then(|| PointerAt::of(at));
                state.pointer_time = at.time;
                false
            }
            _ => false,
        }
    }

    pub(super) fn external_drag_follows_the_pointer(&self) {
        self.with_held_drag(|drag| {
            let latest = self.0.borrow_mut().pointer_at.take();
            if let Some(at) = latest {
                drag.moved(at);
            }
        });
    }

    pub(super) fn external_drag_takes_press(&self, event: &xinput::ButtonPressEvent) -> bool {
        if event.detail == LEFT_BUTTON {
            self.with_held_drag(DragSource::lost_its_button);
        }
        self.external_drag_has_the_pointer()
    }

    pub(super) fn external_drag_takes_release(&self, event: &xinput::ButtonReleaseEvent) -> bool {
        self.with_held_drag(|drag| {
            if event.detail == LEFT_BUTTON {
                drag.released(PointerAt::of(event));
            }
        })
        .is_some()
    }

    pub(super) fn external_drag_has_the_pointer(&self) -> bool {
        let state = self.0.borrow();
        state.drags.last().is_some_and(DragSource::is_held)
    }

    fn check_external_drag(&self, source: xproto::Window) -> Option<Duration> {
        self.external_drag_follows_the_pointer();
        let released = |drag: &mut DragSource| drag.is_held() && !drag.outside.button_is_held();
        if self.with_drag(source, released)? {
            let xcb = self.0.borrow().xcb_connection.clone();
            self.process_x11_events(&xcb).log_err();
            self.with_drag(source, DragSource::lost_its_button);
        }
        let left = self.with_drag(source, DragSource::time_left)?;
        if left.is_none() {
            let state = &mut *self.0.borrow_mut();
            let is_over = |drag: &DragSource| drag.outside.source == source;
            let last = state.drags.iter().position(is_over)?;
            for drag in state.drags.drain(..=last) {
                let gone = state.xcb_connection.destroy_window(drag.outside.source);
                gone.log_err();
            }
            xcb_flush(&state.xcb_connection);
        }
        left
    }
}
