use super::*;
use gpui::{ExternalDragPayload, FileDragPaths, FileDropEvent};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicI64, Ordering},
};

const FILE: &str = "/tmp/100% Übersicht 報告.pdf";
const FILE_URI: &str = "file:///tmp/100%25%20%C3%9Cbersicht%20%E5%A0%B1%E5%91%8A.pdf\r\n";
const NEWER_FILE: &str = "/tmp/newer.txt";
const NEWER_FILE_URI: &str = "file:///tmp/newer.txt\r\n";
const SOURCE: [i32; 4] = [100, 100, 400, 300];
const BELOW_SOURCE: [i32; 4] = [100, 500, 300, 200];
const INSIDE_SOURCE: (i16, i16) = (300, 200);
const BESIDE_SOURCE: (i16, i16) = (50, 50);
const RECEIVER: (i16, i16) = (700, 100);
const OVER_RECEIVER: (i16, i16) = (750, 150);
const OVER_NOTHING: (i16, i16) = (1200, 900);
const CHECK_INTERVAL: Duration = Duration::from_millis(250);
const A_BUSY_APPS_ANSWER: Duration = Duration::from_millis(2500);
const A_KEY_REPEATS: Duration = Duration::from_millis(1200);
const ASKING_AGAIN: Duration = Duration::from_millis(25 * 20);

#[derive(Clone, Copy, PartialEq)]
enum Manner {
    Accepts,
    Answers(Option<&'static [u8]>),
    RefusesAtFirst(usize),
    RefusesElsewhere(usize),
    Refuses,
    AnswersInTurn(&'static [bool]),
    Silent,
    Stalls,
}

struct Receiver<'a> {
    host: &'a PollLoop,
    xcb: RustConnection,
    window: xproto::Window,
    own_window: xproto::Window,
    _outer: Option<RustConnection>,
    manner: Manner,
    asks_at_once: bool,
    asked_at: Cell<xproto::Timestamp>,
    heard: Vec<&'static str>,
    source: xproto::Window,
    last_position: (i16, i16),
    asked_there: usize,
    version: u32,
    files: Option<String>,
    dropped_at: xproto::Timestamp,
    refused: bool,
}

impl<'a> Receiver<'a> {
    fn new(host: &'a PollLoop, manner: Manner, version: u32) -> Self {
        let (xcb, _) = x11rb::connect(None).expect("a receiving X client");
        let root = pointers_root(&xcb);
        let frame = child_window(&xcb, root, RECEIVER, 200);
        let window = child_window(&xcb, frame, (10, 30), 160);
        child_window(&xcb, window, (0, 0), 160);
        set_u32(&xcb, window, b"XdndAware", xproto::AtomEnum::ATOM, version);
        xcb.sync().unwrap();
        Self::on(host, xcb, window, manner)
    }

    fn behind_a_proxy(host: &'a PollLoop) -> Self {
        let outer = Self::new(host, Manner::Accepts, 5);
        let aware = atom(&outer.xcb, b"XdndAware");
        outer.xcb.delete_property(outer.window, aware).unwrap();
        let (xcb, _) = x11rb::connect(None).expect("the proxy's X client");
        let proxy = child_window(&xcb, pointers_root(&xcb), (-50, -50), 10);
        for window in [outer.window, proxy] {
            let kind = xproto::AtomEnum::WINDOW;
            set_u32(&outer.xcb, window, b"XdndProxy", kind, proxy);
        }
        set_u32(&xcb, proxy, b"XdndAware", xproto::AtomEnum::ATOM, 5);
        outer.xcb.sync().unwrap();
        xcb.sync().unwrap();
        Self {
            own_window: proxy,
            _outer: Some(outer.xcb),
            ..Self::on(host, xcb, outer.window, Manner::Accepts)
        }
    }

    fn with_a_stale_proxy(host: &'a PollLoop) -> Self {
        let receiver = Self::new(host, Manner::Accepts, 5);
        let xcb = &receiver.xcb;
        let stale = child_window(xcb, pointers_root(xcb), (-50, -50), 10);
        let kind = xproto::AtomEnum::WINDOW;
        set_u32(xcb, receiver.window, b"XdndProxy", kind, stale);
        xcb.sync().unwrap();
        receiver
    }

    fn on(host: &'a PollLoop, xcb: RustConnection, window: xproto::Window, manner: Manner) -> Self {
        Self {
            host,
            xcb,
            window,
            own_window: window,
            _outer: None,
            manner,
            asks_at_once: false,
            asked_at: Cell::new(0),
            heard: Vec::new(),
            source: x11rb::NONE,
            last_position: (0, 0),
            asked_there: 0,
            version: 0,
            files: None,
            dropped_at: 0,
            refused: false,
        }
    }

    fn frame(&self, root: xproto::Window) -> xproto::Window {
        let mut window = self.window;
        loop {
            let tree = self.xcb.query_tree(window).unwrap().reply().unwrap();
            if tree.parent == root {
                return window;
            }
            window = tree.parent;
        }
    }

    fn tell(&self, source: xproto::Window, kind: &[u8], flags: u32) {
        let action = |name| atom(&self.xcb, name);
        let kind = atom(&self.xcb, kind);
        let manner = match self.manner {
            Manner::RefusesAtFirst(times) if self.times_heard("position") <= times => {
                Manner::Refuses
            }
            Manner::RefusesElsewhere(times)
                if self.last_position != OVER_RECEIVER && self.asked_there <= times =>
            {
                Manner::Refuses
            }
            manner => manner,
        };
        let data = match manner {
            Manner::Accepts
            | Manner::RefusesAtFirst(_)
            | Manner::RefusesElsewhere(_)
            | Manner::AnswersInTurn(_)
            | Manner::Stalls => [self.window, flags, 0, 0, action(b"XdndActionCopy")],
            Manner::Answers(answer) => {
                [self.window, flags, 0, 0, answer.map_or(x11rb::NONE, action)]
            }
            Manner::Refuses | Manner::Silent => [self.window, 0, 0, 0, action(b"XdndActionCopy")],
        };
        let message = xproto::ClientMessageEvent::new(32, source, kind, data);
        self.xcb
            .send_event(false, source, xproto::EventMask::NO_EVENT, message)
            .unwrap()
            .check()
            .expect("a drag's window outlives it, since a late answer to none ends most apps");
    }

    fn listen(&mut self) {
        while let Some(event) = self.xcb.poll_for_event().unwrap() {
            match event {
                Event::ClientMessage(message) => self.hear(message),
                Event::SelectionNotify(answer) if answer.property == x11rb::NONE => {
                    assert_eq!(answer.time, self.asked_at.get());
                    self.refused = true;
                }
                Event::SelectionNotify(answer) => {
                    assert_eq!(answer.time, self.asked_at.get());
                    let kind = xproto::AtomEnum::ANY;
                    let reply = self
                        .xcb
                        .get_property(true, self.own_window, answer.property, kind, 0, 1024)
                        .unwrap()
                        .reply()
                        .unwrap();
                    assert_eq!(reply.type_, atom(&self.xcb, b"text/uri-list"));
                    self.files = Some(String::from_utf8(reply.value).unwrap());
                    if self.manner != Manner::Stalls {
                        self.tell(self.source, b"XdndFinished", 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn hear(&mut self, message: xproto::ClientMessageEvent) {
        assert_eq!(
            message.window, self.window,
            "messages name the window under the pointer"
        );
        let [source, flags, position, time, action] = message.data.as_data32();
        let is = |name: &[u8]| atom(&self.xcb, name) == message.type_;
        let went_to_an_app_that_quit = self.heard.is_empty() && !is(b"XdndEnter");
        if went_to_an_app_that_quit {
            return;
        }
        let is_over = matches!(self.heard.last(), Some(&"enter" | &"position"));
        assert_eq!(is(b"XdndEnter"), !is_over, "one drag at a time");
        assert!(!is_over || source == self.source, "one drag at a time");
        if is(b"XdndEnter") {
            assert_eq!(position, atom(&self.xcb, b"text/uri-list"));
            assert_eq!(
                source,
                drag_owner(&self.xcb),
                "the source owns the selection"
            );
            self.source = source;
            self.version = flags >> 24;
            self.heard.push("enter");
            if self.asks_at_once {
                self.asks_for_the_file(x11rb::CURRENT_TIME);
            }
        } else if is(b"XdndPosition") {
            assert_ne!(time, 0, "a position carries the time of the pointer's move");
            assert_eq!(action, atom(&self.xcb, b"XdndActionCopy"));
            let position = ((position >> 16) as i16, position as i16);
            let is_there = position == self.last_position;
            self.asked_there = if is_there { self.asked_there + 1 } else { 1 };
            self.last_position = position;
            self.heard.push("position");
            let answers = match self.manner {
                Manner::Silent => &[][..],
                Manner::AnswersInTurn(answers) => answers,
                _ => &[true],
            };
            for accepts in answers {
                self.tell(source, b"XdndStatus", u32::from(*accepts));
            }
        } else if is(b"XdndLeave") {
            self.heard.push("leave");
        } else if is(b"XdndDrop") {
            self.heard.push("drop");
            assert_ne!(position, 0, "a drop carries the time of the release");
            self.dropped_at = position;
            if self.manner != Manner::Stalls {
                self.asks_for_the_file(position);
            }
        }
    }

    fn asks_for(&self, format: &[u8], property: xproto::Atom, time: xproto::Timestamp) {
        self.asked_at.set(time);
        let [selection, format] = [&b"XdndSelection"[..], format].map(|name| atom(&self.xcb, name));
        self.xcb
            .convert_selection(self.own_window, selection, format, property, time)
            .unwrap();
        self.xcb.flush().unwrap();
    }

    fn asks_for_the_file(&self, time: xproto::Timestamp) {
        let property = atom(&self.xcb, b"RECEIVED_FILES");
        self.asks_for(b"text/uri-list", property, time);
    }

    fn is_answered(
        &self,
        format: &[u8],
        property: xproto::Atom,
    ) -> Option<(xproto::Atom, xproto::GetPropertyReply)> {
        self.asks_for(format, property, x11rb::CURRENT_TIME);
        let answer = Cell::new(None);
        let arrives = || {
            while let Some(event) = self.xcb.poll_for_event().unwrap() {
                if let Event::SelectionNotify(event) = event {
                    answer.set(Some(event));
                }
            }
            answer.get().is_some()
        };
        self.host.pump_until(arrives, "an answer to a request");
        let answer = answer.get().unwrap();
        let named = [&b"XdndSelection"[..], format].map(|name| atom(&self.xcb, name));
        assert_eq!([answer.selection, answer.target], named);
        assert_eq!(answer.requestor, self.own_window);
        let property = answer.property;
        (property != x11rb::NONE).then(|| {
            let kind = xproto::AtomEnum::ANY;
            let cookie = self
                .xcb
                .get_property(true, self.own_window, property, kind, 0, 1024);
            (property, cookie.unwrap().reply().unwrap())
        })
    }

    fn hears_a_key(&self) -> bool {
        self.xcb.sync().unwrap();
        let mut heard = false;
        while let Some(event) = self.xcb.poll_for_event().unwrap() {
            heard |= matches!(event, Event::KeyPress(_));
        }
        heard
    }

    fn is_handed(&mut self, time: xproto::Timestamp) -> Option<String> {
        self.refused = false;
        self.files = None;
        self.asks_for_the_file(time);
        self.host.pump_until(
            || {
                self.listen();
                self.refused || self.files.is_some()
            },
            "an answer to a request",
        );
        self.files.take()
    }

    fn hears(&mut self, expected: &'static str) {
        self.host.pump_until(
            || {
                self.listen();
                self.heard.last() == Some(&expected)
            },
            expected,
        );
    }

    fn gets_the_file(&mut self) {
        self.host.pump_until(
            || {
                self.listen();
                assert!(!self.refused, "the source hands its files over");
                self.files.is_some()
            },
            "the receiver to read the file list",
        );
        assert_eq!(self.files.as_deref(), Some(FILE_URI));
    }

    fn times_heard(&self, message: &str) -> usize {
        self.heard.iter().filter(|heard| **heard == message).count()
    }
}

fn child_window(
    xcb: &RustConnection,
    parent: xproto::Window,
    (x, y): (i16, i16),
    side: u16,
) -> xproto::Window {
    let window = xcb.generate_id().unwrap();
    let attributes = xproto::CreateWindowAux::new()
        .override_redirect(1)
        .event_mask(xproto::EventMask::KEY_PRESS);
    let kind = xproto::WindowClass::INPUT_OUTPUT;
    xcb.create_window(0, window, parent, x, y, side, side, 0, kind, 0, &attributes)
        .unwrap();
    xcb.map_window(window).unwrap();
    window
}

fn set_u32(
    xcb: &RustConnection,
    window: xproto::Window,
    name: &[u8],
    kind: xproto::AtomEnum,
    value: u32,
) {
    let mode = xproto::PropMode::REPLACE;
    xcb.change_property32(mode, window, atom(xcb, name), kind, &[value])
        .unwrap();
}

fn drag_owner(xcb: &RustConnection) -> xproto::Window {
    let selection = atom(xcb, b"XdndSelection");
    let cookie = xcb.get_selection_owner(selection).unwrap();
    cookie.reply().unwrap().owner
}

fn exists(xcb: &RustConnection, window: xproto::Window) -> bool {
    let cookie = xcb.get_window_attributes(window).unwrap();
    cookie.reply().is_ok()
}

struct Source<'a> {
    host: &'a PollLoop,
    engine: &'a RustConnection,
    window: Rc<dyn PlatformWindow>,
    xid: xproto::Window,
    told: Rc<RefCell<Vec<&'static str>>>,
    moves: Rc<Cell<usize>>,
    at: Rc<Cell<Point<Pixels>>>,
    armed: Rc<Cell<bool>>,
    file: Rc<Cell<&'static str>>,
}

impl<'a> Source<'a> {
    fn new(host: &'a PollLoop, platform: &Rc<dyn Platform>, engine: &'a RustConnection) -> Self {
        let (window, xid) = open_at_the_pointer(platform, engine, 40);
        host.pump_until(|| is_viewable(engine, xid), "the source window to map");
        place(engine, xid, SOURCE);
        host.pump_until(
            || device_bounds(window.as_ref()) == SOURCE,
            "the source window to settle",
        );
        let window: Rc<dyn PlatformWindow> = Rc::from(window);
        assert!(window.can_start_external_drag());
        let told = Rc::new(RefCell::new(Vec::new()));
        let moves = Rc::new(Cell::new(0));
        let file = Rc::new(Cell::new(FILE));
        let at = Rc::new(Cell::new(Point::default()));
        let armed = Rc::new(Cell::new(false));
        window.on_input(Box::new({
            let (window, told, moves) = (Rc::downgrade(&window), told.clone(), moves.clone());
            let (file, at, armed) = (file.clone(), at.clone(), armed.clone());
            move |input| {
                match input {
                    PlatformInput::MouseDown(event) if event.button == MouseButton::Left => {
                        armed.set(true);
                    }
                    PlatformInput::MouseDown(_) => told.borrow_mut().push("another button"),
                    PlatformInput::Scroll(_) => told.borrow_mut().push("scroll"),
                    PlatformInput::MouseUp(_) => told.borrow_mut().push("mouse up"),
                    PlatformInput::MouseMove(_) if armed.take() => {
                        let files = FileDragPaths::new([(PathBuf::from(file.get()), false)]);
                        let window = window.upgrade().expect("the source window is open");
                        assert!(window.start_external_drag(&ExternalDragPayload::Files(files)));
                    }
                    PlatformInput::MouseMove(_) => moves.set(moves.get() + 1),
                    PlatformInput::KeyDown(event) if event.keystroke.key == "escape" => {
                        told.borrow_mut().push("escape");
                    }
                    PlatformInput::FileDrop(event) => told.borrow_mut().push(match event {
                        FileDropEvent::Entered { position, paths } => {
                            at.set(position);
                            assert_eq!(paths.paths(), [PathBuf::from(FILE)]);
                            "entered"
                        }
                        FileDropEvent::ItemsEntered { .. } => "items",
                        FileDropEvent::Pending { .. } => "pending",
                        FileDropEvent::Submit { .. } => "submit",
                        FileDropEvent::Exited => "exited",
                        FileDropEvent::Ended => "ended",
                    }),
                    _ => {}
                }
                DispatchEventResult::default()
            }
        }));
        Self {
            host,
            engine,
            window,
            xid,
            told,
            moves,
            at,
            armed,
            file,
        }
    }

    fn start(&self) {
        let (host, engine) = (self.host, self.engine);
        self.told.borrow_mut().clear();
        let earlier = drag_owner(engine);
        fake_pointer(engine, xproto::MOTION_NOTIFY_EVENT, 0, Some((150, 120)));
        host.pump_for(Duration::from_millis(20));
        fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        point_at(engine, BESIDE_SOURCE);
        host.pump_until(|| drag_owner(engine) != earlier, "the drag to start");
        host.pump_for(Duration::from_millis(20));
        self.moves.set(0);
    }

    fn press_inside(&self, armed: bool) {
        self.told.borrow_mut().clear();
        point_at(self.engine, INSIDE_SOURCE);
        fake_pointer(self.engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        self.host.pump_for(Duration::from_millis(20));
        self.armed.set(armed);
    }

    fn starts_by_itself(&self) {
        let files = FileDragPaths::new([(PathBuf::from(FILE), false)]);
        let files = ExternalDragPayload::Files(files);
        assert!(self.window.start_external_drag(&files));
    }

    fn drag_over(&self, receiver: &mut Receiver) {
        self.start();
        point_at(self.engine, OVER_RECEIVER);
        receiver.hears("position");
    }

    fn is_told(&self, expected: &[&str]) {
        self.host.pump_until(
            || self.told.borrow().len() >= expected.len(),
            "the source window to hear of its drag",
        );
        self.host.pump_for(Duration::from_millis(20));
        assert_eq!(self.told.borrow().as_slice(), expected);
    }

    fn is_done(&self, told: &[&str]) {
        self.is_told(told);
        nothing_stays_grabbed(self.host, self.engine);
    }

    fn close(self) {
        drop(self.window);
        self.host.pump_for(Duration::from_millis(20));
    }
}

fn open_at_the_pointer(
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
    id: u64,
) -> (Box<dyn PlatformWindow>, xproto::Window) {
    let root = pointers_root(engine);
    let screen = |display: &Rc<dyn gpui::PlatformDisplay>| {
        engine.setup().roots[u64::from(display.id()) as usize].root == root
    };
    let display = platform.displays().into_iter().find(screen);
    let params = WindowParams {
        display_id: display.map(|display| display.id()),
        ..window_params()
    };
    open_window_with(platform, id, params)
}

fn pointers_root(engine: &RustConnection) -> xproto::Window {
    let any = engine.setup().roots[0].root;
    engine.query_pointer(any).unwrap().reply().unwrap().root
}

fn move_to_screen(engine: &RustConnection, screen: usize) {
    let root = engine.setup().roots[screen].root;
    engine
        .warp_pointer(
            x11rb::NONE,
            root,
            0,
            0,
            0,
            0,
            OVER_NOTHING.0,
            OVER_NOTHING.1,
        )
        .unwrap();
    engine.sync().unwrap();
}

fn point_at(engine: &RustConnection, at: (i16, i16)) {
    fake_pointer(engine, xproto::MOTION_NOTIFY_EVENT, 0, Some(at));
}

fn let_go(engine: &RustConnection) {
    fake_pointer(engine, xproto::BUTTON_RELEASE_EVENT, 1, None);
}

const ESCAPE: u32 = 0xff1b;
const CAPS_LOCK: u32 = 0xffe5;
const NUM_LOCK: u32 = 0xff7f;
const NEXT_LAYOUT: u32 = 0xfe08;
const LETTER_A: u32 = 0x61;
const LETTER_W: u32 = 0x77;
const SHIFT: u32 = 0xffe1;
const CONTROL: u32 = 0xffe3;
const ALT: u32 = 0xffe9;

fn key(engine: &RustConnection, keysym: u32) -> xproto::Keycode {
    let first = engine.setup().min_keycode;
    let count = engine.setup().max_keycode - first + 1;
    let keys = engine
        .get_keyboard_mapping(first, count)
        .unwrap()
        .reply()
        .unwrap();
    let width = usize::from(keys.keysyms_per_keycode);
    let index = keys.keysyms.iter().position(|&found| found == keysym);
    first + (index.expect("a keyboard has the key") / width) as u8
}

fn locks_on(engine: &RustConnection) -> xproto::KeyButMask {
    let root = pointers_root(engine);
    let pointer = engine.query_pointer(root).unwrap().reply().unwrap();
    pointer.mask & (xproto::KeyButMask::LOCK | xproto::KeyButMask::MOD2)
}

fn press(engine: &RustConnection, keysym: u32) {
    let key = key(engine, keysym);
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, key, None);
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, key, None);
}

struct Shortcut<'a> {
    program: &'a RustConnection,
    key: xproto::Keycode,
    modifiers: xproto::ModMask,
}

impl<'a> Shortcut<'a> {
    fn on_escape(program: &'a RustConnection, modifiers: xproto::ModMask) -> Self {
        let (key, mode) = (key(program, ESCAPE), xproto::GrabMode::ASYNC);
        for screen in &program.setup().roots {
            program
                .grab_key(false, screen.root, modifiers, key, mode, mode)
                .unwrap()
                .check()
                .expect("nobody else holds Escape");
        }
        Self {
            program,
            key,
            modifiers,
        }
    }
}

impl Drop for Shortcut<'_> {
    fn drop(&mut self) {
        for screen in &self.program.setup().roots {
            self.program
                .ungrab_key(self.key, screen.root, self.modifiers)
                .unwrap();
        }
        self.program.sync().unwrap();
    }
}

fn nothing_stays_grabbed(host: &PollLoop, engine: &RustConnection) {
    host.pump_for(Duration::from_millis(20));
    assert!(pointer_is_free(engine), "the pointer is free after a drag");
    drop(Shortcut::on_escape(engine, xproto::ModMask::ANY));
}

pub fn run(host: &PollLoop, platform: &Rc<dyn Platform>, engine: &RustConnection) {
    let source = Source::new(host, platform, engine);
    let private = Manner::Answers(Some(b"XdndActionPrivate"));
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 5), 5);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 3), 3);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 7), 5);
    another_app_receives_the_file(&source, Receiver::new(host, private, 5), 5);
    another_app_receives_the_file(&source, Receiver::behind_a_proxy(host), 5);
    another_app_receives_the_file(&source, Receiver::with_a_stale_proxy(host), 5);
    an_app_hears_of_a_move_before_the_next_check(&source);
    an_app_with_too_old_a_version_hears_nothing(&source);
    a_drag_without_files_stays_in_the_window(&source);
    an_app_learns_the_formats_and_gets_no_other(&source);
    an_app_may_ask_as_soon_as_it_is_entered(&source);
    a_release_nobody_has_read_yet_still_drops(&source);
    a_release_that_never_comes_ends_the_drag(&source);
    a_new_press_after_a_lost_release_starts_afresh(&source);
    other_buttons_reach_nobody_during_a_drag(&source);
    a_dialog_that_opens_mid_drag_does_not_keep_the_drag(&source, platform);
    another_window_that_closes_leaves_the_drag_alone(&source, platform);
    a_busy_app_still_gets_the_drop(&source);
    for manner in [
        Manner::Refuses,
        Manner::AnswersInTurn(&[false, false]),
        Manner::Answers(Some(b"XdndActionMove")),
        Manner::Answers(Some(b"XdndActionAsk")),
        Manner::Answers(None),
    ] {
        an_app_that_does_not_copy_the_file_gets_no_drop(&source, manner);
    }
    for times in [2, 5] {
        an_app_that_refuses_at_first_still_gets_the_drop(&source, times);
    }
    for answers in [
        &[false, true][..],
        &[true, false],
        &[false, true, false],
        &[true, false, true],
    ] {
        for rests in [true, false] {
            an_apps_last_word_counts(&source, answers, rests);
        }
    }
    for times in [2, usize::MAX] {
        a_yes_on_the_way_does_not_decide(&source, times);
    }
    for manner in [Manner::Refuses, Manner::Silent] {
        a_new_drag_replaces_one_the_same_app_has_not_taken(&source, manner);
    }
    overlapping_drags_never_mix_up_their_files(&source);
    an_app_that_never_finishes_keeps_no_files_from_others(&source);
    let mut silent = Receiver::new(host, Manner::Silent, 5);
    a_silent_app_holds_up_nothing(&source, &mut silent);
    an_app_that_quits_under_the_pointer_holds_up_nothing(&source);
    an_app_that_quits_while_it_is_asked_again_holds_up_nothing(&source);
    let typed_in = Receiver::new(host, Manner::Accepts, 5);
    escape_cancels_the_drag_and_nobody_else_hears_it(&source, &typed_in);
    let (caps, num) = (xproto::KeyButMask::LOCK, xproto::KeyButMask::MOD2);
    for (locks, on) in [
        (&[CAPS_LOCK][..], caps),
        (&[NUM_LOCK], num),
        (&[CAPS_LOCK, NUM_LOCK], caps | num),
    ] {
        locks.iter().for_each(|lock| press(engine, *lock));
        assert_eq!(locks_on(engine), on);
        escape_cancels_the_drag_and_nobody_else_hears_it(&source, &typed_in);
        locks.iter().for_each(|lock| press(engine, *lock));
        assert_eq!(locks_on(engine), xproto::KeyButMask::default());
    }
    an_escape_held_after_it_cancelled_a_drag_reaches_nobody(&source, &typed_in);
    escape_is_known_by_its_name_not_its_place(&source, &typed_in);
    drop(typed_in);
    escape_let_go_after_an_earlier_drag_cancels_no_other(&source);
    escape_with_a_modifier_is_not_the_drags(&source);
    escape_leaves_it_to_real_focus_whether_the_window_is_active(&source);
    a_key_let_go_while_a_drag_has_the_keyboard_is_known(&source, platform);
    a_drag_works_while_another_program_keeps_escape(&source);
    a_drag_back_into_its_window_ends_there(&source);
    a_release_over_nothing_ends_the_drag(&source);
    a_drag_begins_where_the_pointer_is(&source);
    a_move_from_before_the_press_is_not_the_drags(&source);
    a_page_inside_the_window_receives_the_file(&source);
    silent.hears("leave");
    host.pump_for(Duration::from_millis(20));
    silent.tell(silent.source, b"XdndStatus", 1);
    assert_eq!(silent.times_heard("position"), 1);
    assert_eq!(silent.times_heard("drop"), 0);
    source.close();
    for key_down in [false, true] {
        closing_the_window_mid_drag_ends_the_drag(host, platform, engine, key_down);
    }
    if engine.setup().roots.len() > 1 {
        a_drag_from_a_second_screen_works_there_and_on_the_first(host, platform, engine);
        move_to_screen(engine, 0);
    } else {
        eprintln!("attached_linux: a drag on a second screen skipped, there is only one");
    }
    let scaled_app = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(SCALED_APP)
        .env("GPUI_X11_SCALE_FACTOR", "2")
        .status();
    assert!(scaled_app.unwrap().success());
}

fn another_app_receives_the_file(source: &Source, mut receiver: Receiver, version: u32) {
    source.start();
    for step in 0..20 {
        point_at(source.engine, (OVER_RECEIVER.0 + step, OVER_RECEIVER.1));
    }
    receiver.hears("position");
    assert_eq!(receiver.heard[..2], ["enter", "position"]);
    assert_eq!(receiver.version, version);
    let_go(source.engine);
    receiver.gets_the_file();
    assert_eq!(
        receiver.last_position,
        (OVER_RECEIVER.0 + 19, OVER_RECEIVER.1)
    );
    assert_eq!(receiver.times_heard("enter"), 1);
    assert_eq!(receiver.times_heard("drop"), 1);
    assert_eq!(receiver.times_heard("leave"), 0);
    source.is_done(&["ended"]);
    let window = receiver.xcb.get_window_attributes(receiver.window).unwrap();
    assert_eq!(
        window.reply().unwrap().all_event_masks,
        xproto::EventMask::KEY_PRESS,
        "nobody else listens to an app's window after its drop"
    );
    assert_eq!(
        source.moves.get(),
        0,
        "the drag keeps the pointer's moves to itself"
    );
}

fn an_app_hears_of_a_move_before_the_next_check(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    let waits = (1..=8).map(|step| {
        let (at, moved_at) = ((OVER_RECEIVER.0 + step, OVER_RECEIVER.1), Instant::now());
        point_at(source.engine, at);
        source.host.pump_until(
            || {
                receiver.listen();
                receiver.last_position == at
            },
            "the receiver to hear of a move",
        );
        moved_at.elapsed()
    });
    let shortest = waits.min().unwrap();
    assert!(shortest < CHECK_INTERVAL / 2, "it waited {shortest:?}");
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn an_app_with_too_old_a_version_hears_nothing(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 2);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    source.is_done(&["ended"]);
    receiver.listen();
    assert!(receiver.heard.is_empty());
}

fn a_drag_without_files_stays_in_the_window(source: &Source) {
    let owner = drag_owner(source.engine);
    let relative = FileDragPaths::new([(PathBuf::from("no/file/url"), false)]);
    for payload in [
        ExternalDragPayload::Files(relative),
        ExternalDragPayload::Text("text".into()),
    ] {
        assert!(!source.window.start_external_drag(&payload));
    }
    assert_eq!(drag_owner(source.engine), owner);
    nothing_stays_grabbed(source.host, source.engine);
}

fn an_app_that_does_not_copy_the_file_gets_no_drop(source: &Source, manner: Manner) {
    let mut receiver = Receiver::new(source.host, manner, 5);
    source.drag_over(&mut receiver);
    let let_go_at = Instant::now();
    let_go(source.engine);
    receiver.hears("leave");
    assert!(
        let_go_at.elapsed() >= ASKING_AGAIN,
        "a page has time to look"
    );
    assert_eq!(receiver.times_heard("drop"), 0);
    let asked = receiver.times_heard("position");
    assert!((3..=2 + 25).contains(&asked), "it was asked {asked} times");
    source.is_done(&["ended"]);
}

fn an_app_that_refuses_at_first_still_gets_the_drop(source: &Source, times: usize) {
    let mut receiver = Receiver::new(source.host, Manner::RefusesAtFirst(times), 5);
    source.drag_over(&mut receiver);
    let at = (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1);
    point_at(source.engine, at);
    let_go(source.engine);
    point_at(source.engine, INSIDE_SOURCE);
    receiver.gets_the_file();
    assert!(receiver.times_heard("position") > times);
    assert_eq!(receiver.last_position, at, "where the button was let go");
    assert_eq!(receiver.times_heard("drop"), 1);
    source.is_done(&["ended"]);
}

fn an_apps_last_word_counts(source: &Source, answers: &'static [bool], rests: bool) {
    let mut receiver = Receiver::new(source.host, Manner::AnswersInTurn(answers), 5);
    if rests {
        source.drag_over(&mut receiver);
        source.host.pump_for(Duration::from_millis(50));
    } else {
        source.start();
        point_at(source.engine, OVER_RECEIVER);
    }
    let let_go_at = Instant::now();
    let_go(source.engine);
    let takes_it = answers.ends_with(&[true]);
    if takes_it {
        receiver.gets_the_file();
    } else {
        receiver.hears("leave");
        assert!(let_go_at.elapsed() >= ASKING_AGAIN);
    }
    source.host.pump_for(Duration::from_millis(50));
    receiver.listen();
    assert_eq!(receiver.times_heard("drop"), usize::from(takes_it));
    assert_eq!(receiver.times_heard("leave"), usize::from(!takes_it));
    source.is_done(&["ended"]);
}

fn a_yes_on_the_way_does_not_decide(source: &Source, times: usize) {
    let mut receiver = Receiver::new(source.host, Manner::RefusesElsewhere(times), 5);
    source.drag_over(&mut receiver);
    source.host.pump_for(Duration::from_millis(20));
    let at = (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1);
    point_at(source.engine, at);
    let let_go_at = Instant::now();
    let_go(source.engine);
    if times == usize::MAX {
        receiver.hears("leave");
        assert!(let_go_at.elapsed() >= ASKING_AGAIN);
        source.host.pump_for(Duration::from_millis(50));
        receiver.listen();
        assert_eq!(receiver.times_heard("drop"), 0);
    } else {
        receiver.gets_the_file();
        assert_eq!(receiver.times_heard("drop"), 1);
    }
    assert_eq!(receiver.last_position, at, "where the button was let go");
    assert_eq!(receiver.heard.first(), Some(&"enter"));
    assert_eq!(receiver.times_heard("enter"), 1);
    source.is_done(&["ended"]);
}

fn a_new_drag_replaces_one_the_same_app_has_not_taken(source: &Source, manner: Manner) {
    let mut receiver = Receiver::new(source.host, manner, 5);
    source.drag_over(&mut receiver);
    let_go(source.engine);
    source.host.pump_for(Duration::from_millis(50));
    receiver.listen();
    assert_eq!(receiver.times_heard("leave"), 0, "it still waits");
    let first = receiver.source;
    source.file.set(NEWER_FILE);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    source.host.pump_until(
        || {
            receiver.listen();
            receiver.source != first && receiver.heard.last() == Some(&"position")
        },
        "the app to hear of the new drag",
    );
    receiver.manner = Manner::Stalls;
    for drag in [first, receiver.source] {
        receiver.tell(drag, b"XdndStatus", 1);
    }
    let_go(source.engine);
    receiver.hears("drop");
    let time = receiver.dropped_at;
    assert_eq!(receiver.is_handed(time).as_deref(), Some(NEWER_FILE_URI));
    receiver.tell(receiver.source, b"XdndFinished", 1);
    source.host.pump_for(ASKING_AGAIN);
    receiver.listen();
    assert_eq!(receiver.times_heard("drop"), 1);
    assert_eq!(receiver.times_heard("leave"), 1);
    source.file.set(FILE);
    source.is_done(&["ended"]);
}

fn an_app_that_quits_while_it_is_asked_again_holds_up_nothing(source: &Source) {
    let mut asked = Receiver::new(source.host, Manner::Refuses, 5);
    source.drag_over(&mut asked);
    let_go(source.engine);
    source.host.pump_until(
        || {
            asked.listen();
            asked.times_heard("position") > 3
        },
        "the app to be asked again",
    );
    assert_eq!(asked.times_heard("leave"), 0);
    drop(asked);
    let mut next = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut next);
    let_go(source.engine);
    next.gets_the_file();
    source.is_done(&["ended"]);
}

fn an_app_learns_the_formats_and_gets_no_other(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    let [targets, uri_list, property] = [&b"TARGETS"[..], b"text/uri-list", b"RECEIVED_FILES"]
        .map(|name| atom(&receiver.xcb, name));
    let (_, formats) = receiver.is_answered(b"TARGETS", property).unwrap();
    assert_eq!(formats.type_, u32::from(xproto::AtomEnum::ATOM));
    let formats: Vec<_> = formats.value32().unwrap().collect();
    assert_eq!(formats, [targets, uri_list]);
    assert!(receiver.is_answered(b"UTF8_STRING", property).is_none());
    let (chosen, files) = receiver.is_answered(b"text/uri-list", x11rb::NONE).unwrap();
    assert_eq!(chosen, uri_list, "without a property the format names it");
    assert_eq!(files.value, FILE_URI.as_bytes());
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn an_app_may_ask_as_soon_as_it_is_entered(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Stalls, 5);
    receiver.asks_at_once = true;
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    receiver.gets_the_file();
    let_go(source.engine);
    receiver.hears("drop");
    receiver.tell(receiver.source, b"XdndFinished", 1);
    source.is_done(&["ended"]);
}

fn a_release_nobody_has_read_yet_still_drops(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    let (busy_server, _) = x11rb::connect(None).expect("another X client");
    busy_server.grab_server().unwrap();
    busy_server.sync().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(CHECK_INTERVAL);
        let_go(&busy_server);
    });
    receiver.gets_the_file();
    release.join().unwrap();
    source.is_done(&["ended"]);
}

fn a_release_that_never_comes_ends_the_drag(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    engine.unmap_window(source.xid).unwrap();
    engine.sync().unwrap();
    let_go(engine);
    receiver.hears("leave");
    source.is_told(&["ended"]);
    assert_eq!(receiver.times_heard("drop"), 0);
    engine.map_window(source.xid).unwrap();
    host.pump_until(|| is_viewable(engine, source.xid), "the window to be back");
    nothing_stays_grabbed(host, engine);
}

fn a_new_press_after_a_lost_release_starts_afresh(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    source.start();
    engine.unmap_window(source.xid).unwrap();
    engine.sync().unwrap();
    let_go(engine);
    engine.map_window(source.xid).unwrap();
    engine.sync().unwrap();
    source.file.set(NEWER_FILE);
    point_at(engine, INSIDE_SOURCE);
    fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
    point_at(engine, BESIDE_SOURCE);
    host.pump_for(Duration::from_millis(20));
    point_at(engine, OVER_RECEIVER);
    receiver.hears("position");
    let_go(engine);
    receiver.hears("drop");
    host.pump_until(
        || {
            receiver.listen();
            receiver.files.is_some()
        },
        "the file of the new drag",
    );
    assert_eq!(receiver.files.as_deref(), Some(NEWER_FILE_URI));
    source.file.set(FILE);
    source.is_done(&["ended", "ended"]);
}

fn other_buttons_reach_nobody_during_a_drag(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    for button in [3, 4, 5, 8] {
        fake_pointer(source.engine, xproto::BUTTON_PRESS_EVENT, button, None);
        fake_pointer(source.engine, xproto::BUTTON_RELEASE_EVENT, button, None);
    }
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn a_dialog_that_opens_mid_drag_does_not_keep_the_drag(
    source: &Source,
    platform: &Rc<dyn Platform>,
) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    focus_window(source.host, source.engine, source.xid);
    source.drag_over(&mut receiver);
    let params = WindowParams {
        kind: WindowKind::Dialog,
        bounds: Bounds::new(point(px(600.), px(600.)), size(px(200.), px(100.))),
        ..window_params()
    };
    let (dialog, xid) = open_window_with(platform, 49, params);
    assert_eq!(transient_for(source.engine, xid), Some(source.xid));
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
    drop(dialog);
    source.host.pump_for(Duration::from_millis(20));
}

fn another_window_that_closes_leaves_the_drag_alone(source: &Source, platform: &Rc<dyn Platform>) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    let (other, _) = open_window_with(platform, 50, window_params());
    source.host.pump_for(Duration::from_millis(20));
    let root = pointers_root(source.engine);
    for window in [source.xid, receiver.frame(root)] {
        let above = xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE);
        source.engine.configure_window(window, &above).unwrap();
    }
    source.engine.sync().unwrap();
    source.drag_over(&mut receiver);
    drop(other);
    source.host.pump_for(Duration::from_millis(20));
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn a_busy_app_still_gets_the_drop(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Silent, 5);
    source.drag_over(&mut receiver);
    let_go(source.engine);
    source.is_told(&["ended"]);
    source.host.pump_for(A_BUSY_APPS_ANSWER);
    receiver.manner = Manner::Accepts;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.gets_the_file();
}

fn overlapping_drags_never_mix_up_their_files(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let (file, newer_file) = (Some(FILE_URI.into()), Some(NEWER_FILE_URI.into()));
    let mut receiver = Receiver::new(host, Manner::Stalls, 5);
    source.start();
    point_at(engine, OVER_RECEIVER);
    let_go(engine);
    receiver.hears("drop");
    let (first, first_drop) = (receiver.source, receiver.dropped_at);
    host.pump_for(2 * CHECK_INTERVAL);
    source.file.set(NEWER_FILE);
    source.drag_over(&mut receiver);
    assert_eq!(receiver.is_handed(first_drop), file);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), None);
    host.pump_for(Duration::from_millis(20));
    receiver.manner = Manner::Silent;
    let_go(engine);
    host.pump_for(Duration::from_millis(20));
    receiver.tell(first, b"XdndStatus", 0);
    host.pump_for(Duration::from_millis(20));
    receiver.manner = Manner::Stalls;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.hears("drop");
    let (second, second_drop) = (receiver.source, receiver.dropped_at);
    assert_eq!(receiver.is_handed(second_drop), newer_file);
    assert_eq!(receiver.is_handed(first_drop), file);
    Receiver::new(host, Manner::Accepts, 5).tell(first, b"XdndFinished", 1);
    assert_eq!(receiver.is_handed(first_drop), file);
    receiver.tell(first, b"XdndFinished", 1);
    assert_eq!(receiver.is_handed(first_drop), None);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), newer_file);
    let window = std::mem::replace(&mut receiver.window, x11rb::NONE);
    receiver.tell(second, b"XdndFinished", 1);
    receiver.window = window;
    assert_eq!(receiver.is_handed(second_drop), None);
    source.drag_over(&mut receiver);
    press(engine, ESCAPE);
    receiver.hears("leave");
    receiver.tell(receiver.source, b"XdndStatus", 1);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), None);
    let_go(engine);
    source.file.set(FILE);
    source.is_done(&["ended"]);
}

fn an_app_that_never_finishes_keeps_no_files_from_others(source: &Source) {
    let (host, now) = (source.host, x11rb::CURRENT_TIME);
    let (file, newer_file) = (Some(FILE_URI.into()), Some(NEWER_FILE_URI.into()));
    let mut stuck = Receiver::new(host, Manner::Stalls, 5);
    source.drag_over(&mut stuck);
    let_go(source.engine);
    stuck.hears("drop");
    source.file.set(NEWER_FILE);
    let mut other = Receiver::new(host, Manner::Stalls, 5);
    source.drag_over(&mut other);
    assert_eq!(other.is_handed(now), newer_file);
    assert_eq!(stuck.is_handed(now), file);
    let_go(source.engine);
    other.hears("drop");
    assert_eq!(other.is_handed(now), newer_file);
    let window = stuck.window;
    stuck.xcb.destroy_window(window).unwrap();
    stuck.xcb.sync().unwrap();
    other.tell(other.source, b"XdndFinished", 1);
    drop(other);
    let root = pointers_root(&stuck.xcb);
    stuck.window = child_window(&stuck.xcb, root, RECEIVER, 200);
    stuck.own_window = stuck.window;
    let aware = xproto::AtomEnum::ATOM;
    set_u32(&stuck.xcb, stuck.window, b"XdndAware", aware, 5);
    stuck.xcb.sync().unwrap();
    assert_eq!(stuck.is_handed(now), file, "it only closed the window");
    source.drag_over(&mut stuck);
    assert_eq!(stuck.is_handed(now), newer_file);
    let_go(source.engine);
    stuck.hears("drop");
    stuck.tell(stuck.source, b"XdndFinished", 1);
    source.file.set(FILE);
    let window = an_app_quits_while_it_takes_a_drop(source);
    let mut restarted = Receiver::new(host, Manner::Stalls, 5);
    assert_eq!(
        restarted.window, window,
        "X gives a new app the IDs of one that quit"
    );
    source.drag_over(&mut restarted);
    let_go(source.engine);
    restarted.hears("drop");
    assert_eq!(restarted.is_handed(now), file);
    source.is_done(&["ended"]);
}

pub const STUCK_APP: &str = "a stuck app";

pub fn be_a_stuck_app() {
    let host = PollLoop::default();
    let mut receiver = Receiver::new(&host, Manner::Stalls, 5);
    receiver.asks_at_once = true;
    println!("{}", receiver.window);
    receiver.hears("drop");
    receiver.gets_the_file();
    println!("got it");
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

fn an_app_quits_while_it_takes_a_drop(source: &Source) -> xproto::Window {
    let piped = std::process::Stdio::piped;
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(STUCK_APP)
        .stdin(piped())
        .stdout(piped())
        .spawn()
        .unwrap();
    let output = std::io::BufReader::new(app.stdout.take().unwrap());
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufRead::lines(output).map_while(Result::ok) {
            tell.send(line).unwrap();
        }
    });
    let window = told.recv().unwrap().parse().unwrap();
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    source
        .host
        .pump_until(|| told.try_recv().is_ok(), "the other app to get its drop");
    app.kill().unwrap();
    app.wait().unwrap();
    source.host.pump_for(Duration::from_millis(20));
    window
}

fn a_silent_app_holds_up_nothing(source: &Source, receiver: &mut Receiver) {
    source.drag_over(receiver);
    point_at(source.engine, (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1));
    let_go(source.engine);
    source.is_done(&["ended"]);
    receiver.listen();
    assert_eq!(receiver.heard, ["enter", "position"]);
}

fn an_app_that_quits_under_the_pointer_holds_up_nothing(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Silent, 5);
    source.drag_over(&mut receiver);
    drop(receiver);
    let _keeps_the_window_ids_apart = x11rb::connect(None).expect("an X client");
    let mut next = Receiver::new(source.host, Manner::Accepts, 5);
    point_at(source.engine, (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1));
    let_go(source.engine);
    next.gets_the_file();
    source.is_done(&["ended"]);
}

fn escape_cancels_the_drag_and_nobody_else_hears_it(source: &Source, typed_in: &Receiver) {
    let engine = source.engine;
    let (window_manager, _) = x11rb::connect(None).expect("a window manager's X client");
    let alt_escape = Shortcut::on_escape(&window_manager, xproto::ModMask::M1);
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    let focus = xproto::InputFocus::PARENT;
    typed_in
        .xcb
        .set_input_focus(focus, typed_in.window, x11rb::CURRENT_TIME)
        .unwrap();
    typed_in.hears_a_key();
    source.drag_over(&mut receiver);
    press(engine, ESCAPE);
    receiver.hears("leave");
    source.is_told(&["ended"]);
    assert!(!typed_in.hears_a_key(), "the drag's Escape is its own");
    point_at(engine, INSIDE_SOURCE);
    point_at(engine, OVER_RECEIVER);
    source.host.pump_for(Duration::from_millis(50));
    assert_eq!(
        source.moves.get(),
        0,
        "moves with the button still held start no other drag"
    );
    let_go(engine);
    source.is_told(&["ended"]);
    receiver.listen();
    assert_eq!(receiver.times_heard("drop"), 0);
    drop(alt_escape);
    nothing_stays_grabbed(source.host, engine);
    press(engine, ESCAPE);
    assert!(typed_in.hears_a_key(), "Escape is back with everybody");
}

fn an_escape_held_after_it_cancelled_a_drag_reaches_nobody(source: &Source, typed_in: &Receiver) {
    let (engine, host) = (source.engine, source.host);
    let escape = key(engine, ESCAPE);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    typed_in.hears_a_key();
    source.drag_over(&mut receiver);
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, escape, None);
    receiver.hears("leave");
    host.pump_for(A_KEY_REPEATS);
    let_go(engine);
    host.pump_for(CHECK_INTERVAL);
    assert!(!typed_in.hears_a_key(), "a held Escape stays the drag's");
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, escape, None);
    source.is_done(&["ended"]);
    press(engine, ESCAPE);
    assert!(typed_in.hears_a_key(), "Escape is back with everybody");
}

fn escape_is_known_by_its_name_not_its_place(source: &Source, typed_in: &Receiver) {
    let (engine, host) = (source.engine, source.host);
    let last_key = engine.setup().max_keycode;
    let next_layout = last_key - 1;
    assert!(key(engine, ESCAPE) < next_layout);
    let named = |key, names: &[u32]| {
        engine
            .change_keyboard_mapping(1, key, names.len() as u8, names)
            .unwrap();
        engine.sync().unwrap();
        host.pump_for(Duration::from_millis(50));
    };
    let tap = |key| {
        fake_pointer(engine, xproto::KEY_PRESS_EVENT, key, None);
        fake_pointer(engine, xproto::KEY_RELEASE_EVENT, key, None);
        host.pump_for(Duration::from_millis(20));
    };
    named(next_layout, &[NEXT_LAYOUT]);
    let in_the_first = [ESCAPE, x11rb::NO_SYMBOL, LETTER_A, x11rb::NO_SYMBOL];
    let in_the_second = [LETTER_A, x11rb::NO_SYMBOL, ESCAPE, x11rb::NO_SYMBOL];
    for (names, layout) in [(in_the_first, 0), (in_the_second, 1)] {
        named(last_key, &names);
        (0..layout).for_each(|_| tap(next_layout));
        typed_in.hears_a_key();
        let mut receiver = Receiver::new(host, Manner::Accepts, 5);
        source.drag_over(&mut receiver);
        tap(last_key);
        receiver.hears("leave");
        let_go(engine);
        source.is_done(&["ended"]);
        assert!(!typed_in.hears_a_key());
        (0..layout).for_each(|_| tap(next_layout));
    }
    [next_layout, last_key].map(|key| named(key, &[x11rb::NO_SYMBOL]));
}

fn escape_with_a_modifier_is_not_the_drags(source: &Source) {
    let engine = source.engine;
    let focus = xproto::InputFocus::PARENT;
    engine
        .set_input_focus(focus, source.xid, x11rb::CURRENT_TIME)
        .unwrap();
    for modifier in [SHIFT, CONTROL, ALT].map(|modifier| key(engine, modifier)) {
        let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
        source.drag_over(&mut receiver);
        fake_pointer(engine, xproto::KEY_PRESS_EVENT, modifier, None);
        press(engine, ESCAPE);
        fake_pointer(engine, xproto::KEY_RELEASE_EVENT, modifier, None);
        source.is_told(&["escape"]);
        let_go(engine);
        receiver.gets_the_file();
        source.is_done(&["escape", "ended"]);
    }
}

fn escape_let_go_after_an_earlier_drag_cancels_no_other(source: &Source) {
    let engine = source.engine;
    let escape = key(engine, ESCAPE);
    let repeats = |mode| {
        let once = xproto::ChangeKeyboardControlAux::new()
            .key(u32::from(escape))
            .auto_repeat_mode(mode);
        engine.change_keyboard_control(&once).unwrap();
    };
    repeats(xproto::AutoRepeatMode::OFF);
    source.start();
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, escape, None);
    source.is_told(&["ended"]);
    let_go(engine);
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, escape, None);
    source.host.pump_for(Duration::from_millis(20));
    let_go(engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
    repeats(xproto::AutoRepeatMode::ON);
}

fn escape_leaves_it_to_real_focus_whether_the_window_is_active(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let other = Receiver::new(host, Manner::Accepts, 5);
    let (told, mut was_active) = (source.told.clone(), true);
    let window = &source.window;
    window.on_active_status_change(Box::new(move |active| {
        if std::mem::replace(&mut was_active, active) != active {
            told.borrow_mut().push("focus changed");
        }
    }));
    for focused in [source.xid, other.window] {
        engine
            .set_input_focus(xproto::InputFocus::PARENT, focused, x11rb::CURRENT_TIME)
            .unwrap();
        engine.sync().unwrap();
        host.pump_for(Duration::from_millis(20));
        source.start();
        point_at(engine, INSIDE_SOURCE);
        source.is_told(&["entered"]);
        press(engine, ESCAPE);
        source.is_told(&["entered", "exited", "ended"]);
        let_go(engine);
        source.is_done(&["entered", "exited", "ended"]);
    }
    let (window_manager, _) = x11rb::connect(None).expect("a window manager's X client");
    let focus = |window| {
        window_manager
            .set_input_focus(xproto::InputFocus::PARENT, window, x11rb::CURRENT_TIME)
            .unwrap();
        window_manager.sync().unwrap();
        host.pump_for(Duration::from_millis(20));
    };
    let grab = |window| {
        let mode = xproto::GrabMode::ASYNC;
        let grabbed = window_manager
            .grab_keyboard(false, window, x11rb::CURRENT_TIME, mode, mode)
            .unwrap();
        assert_eq!(grabbed.reply().unwrap().status, xproto::GrabStatus::SUCCESS);
        host.pump_for(Duration::from_millis(20));
    };
    let ungrab = || {
        window_manager.ungrab_keyboard(x11rb::CURRENT_TIME).unwrap();
        window_manager.sync().unwrap();
        host.pump_for(Duration::from_millis(20));
    };
    for (focused, grabbing) in [(source.xid, other.window), (other.window, source.xid)] {
        focus(focused);
        source.told.borrow_mut().clear();
        grab(grabbing);
        source.is_told(&["focus changed"]);
        ungrab();
        source.is_told(&["focus changed", "focus changed"]);
    }
    for let_go_first in [false, true] {
        focus(source.xid);
        source.start();
        grab(pointers_root(engine));
        let steps: [&dyn Fn(); 2] = [&|| focus(other.window), &ungrab];
        steps[usize::from(let_go_first)]();
        steps[usize::from(!let_go_first)]();
        source.is_told(&["focus changed"]);
        let_go(engine);
        source.is_done(&["focus changed", "ended"]);
    }
    window.on_active_status_change(Box::new(|_| {}));
}

fn a_key_let_go_while_a_drag_has_the_keyboard_is_known(
    source: &Source,
    platform: &Rc<dyn Platform>,
) {
    let (host, engine) = (source.host, source.engine);
    let [w, a, escape] = [LETTER_W, LETTER_A, ESCAPE].map(|keysym| key(engine, keysym));
    let goes = |key, down| {
        let kind = [xproto::KEY_RELEASE_EVENT, xproto::KEY_PRESS_EVENT][usize::from(down)];
        fake_pointer(engine, kind, key, None);
        host.pump_for(Duration::from_millis(50));
    };
    let held = || {
        let names = ["w", "a", "escape"].into_iter();
        let is_held = |name: &&str| gpui::key_hold(&[name.to_string()]).survived_a_closing();
        names.filter(is_held).collect::<Vec<_>>()
    };
    focus_window(host, engine, source.xid);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    let (closes, closing) = open_at_the_pointer(platform, engine, 41);
    host.pump_until(|| is_viewable(engine, closing), "a second window to map");
    place(engine, closing, BELOW_SOURCE);
    focus_window(host, engine, source.xid);
    goes(w, true);
    goes(a, true);
    source.drag_over(&mut receiver);
    goes(escape, true);
    receiver.hears("leave");
    drop(closes);
    host.pump_for(A_KEY_REPEATS);
    let still_down = xproto::KeyReleaseEvent {
        response_type: xproto::KEY_RELEASE_EVENT,
        detail: escape,
        root: pointers_root(engine),
        event: pointers_root(engine),
        same_screen: true,
        ..Default::default()
    };
    let repeats_once = || {
        let mask = xproto::EventMask::NO_EVENT;
        let sent = engine.send_event(false, source.xid, mask, still_down);
        sent.unwrap();
        engine.sync().unwrap();
        host.pump_for(Duration::from_millis(50));
    };
    repeats_once();
    assert_eq!(held(), ["w", "a", "escape"], "a repeat lets nothing go");
    goes(w, false);
    goes(a, false);
    repeats_once();
    host.pump_until(|| held() == ["escape"], "two keys to be let go meanwhile");
    let window = &source.window;
    window.on_active_status_change(Box::new(|_| gpui::note_key_repeats(false)));
    gpui::note_key_repeats(true);
    goes(escape, false);
    host.pump_until(|| held().is_empty(), "the drag's Escape to be let go");
    host.pump_until(|| !gpui::key_repeats(), "the window to hear of its keys");
    window.on_active_status_change(Box::new(|_| {}));
    let_go(engine);
    source.is_done(&["ended"]);
}

fn a_drag_works_while_another_program_keeps_escape(source: &Source) {
    let (program, _) = x11rb::connect(None).expect("another X client");
    let every_escape = Shortcut::on_escape(&program, xproto::ModMask::ANY);
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_told(&["ended"]);
    drop(every_escape);
    nothing_stays_grabbed(source.host, source.engine);
}

fn a_drag_back_into_its_window_ends_there(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.drag_over(&mut receiver);
    point_at(source.engine, INSIDE_SOURCE);
    receiver.hears("leave");
    source.is_told(&["entered"]);
    assert_eq!(source.at.get(), point(px(200.), px(100.)));
    let_go(source.engine);
    source.is_done(&["entered", "pending", "submit", "ended"]);
    assert_eq!(source.moves.get(), 0, "the drag speaks for the pointer");
    assert_eq!(receiver.times_heard("drop"), 0);
}

fn a_release_over_nothing_ends_the_drag(source: &Source) {
    source.start();
    point_at(source.engine, OVER_NOTHING);
    let_go(source.engine);
    source.is_done(&["ended"]);
    let moves = source.moves.get();
    point_at(source.engine, INSIDE_SOURCE);
    source.host.pump_until(
        || source.moves.get() > moves,
        "the window to follow the pointer again",
    );
}

fn a_drag_begins_where_the_pointer_is(source: &Source) {
    let engine = source.engine;
    for starts_late in [false, true] {
        let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
        source.press_inside(!starts_late);
        point_at(engine, OVER_RECEIVER);
        if starts_late {
            source.host.pump_for(Duration::from_millis(20));
            source.starts_by_itself();
        }
        receiver.hears("position");
        assert_eq!(receiver.last_position, OVER_RECEIVER);
        let_go(engine);
        receiver.gets_the_file();
        source.is_done(&["ended"]);
    }
}

fn a_move_from_before_the_press_is_not_the_drags(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.press_inside(false);
    source.starts_by_itself();
    source.host.pump_for(Duration::from_millis(50));
    source.is_told(&[]);
    point_at(source.engine, OVER_RECEIVER);
    receiver.hears("position");
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn a_page_inside_the_window_receives_the_file(source: &Source) {
    let (xcb, _) = x11rb::connect(None).expect("the page's X client");
    let page = child_window(&xcb, source.xid, (200, 100), 150);
    set_u32(&xcb, page, b"XdndAware", xproto::AtomEnum::ATOM, 5);
    xcb.sync().unwrap();
    let mut receiver = Receiver::on(source.host, xcb, page, Manner::Accepts);
    source
        .host
        .pump_until(|| is_viewable(source.engine, page), "the page to show");
    source.start();
    point_at(source.engine, (350, 250));
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_done(&["ended"]);
}

fn closing_the_window_mid_drag_ends_the_drag(
    host: &PollLoop,
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
    key_down: bool,
) {
    let source = Source::new(host, platform, engine);
    let mut receiver = Receiver::new(host, Manner::Silent, 5);
    source.drag_over(&mut receiver);
    let key_goes = |kind| {
        if key_down {
            fake_pointer(engine, kind, key(engine, LETTER_A), None);
            host.pump_for(Duration::from_millis(20));
        }
    };
    let is_held = || gpui::key_hold(&["a".to_owned()]).survived_a_closing();
    key_goes(xproto::KEY_PRESS_EVENT);
    source.close();
    receiver.hears("leave");
    drop(Shortcut::on_escape(engine, xproto::ModMask::ANY));
    assert_eq!(is_held(), key_down, "a key that stays down is known");
    key_goes(xproto::KEY_RELEASE_EVENT);
    host.pump_until(|| !is_held(), "a key let go to be known, too");
    let_go(engine);
    nothing_stays_grabbed(host, engine);
}

fn a_key_held_as_its_window_closes_is_known_until_let_go(
    host: &PollLoop,
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
) {
    let source = Source::new(host, platform, engine);
    let held = || gpui::key_hold(&["a".to_owned()]).survived_a_closing();
    let letter = key(engine, LETTER_A);
    focus_window(host, engine, source.xid);
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, letter, None);
    host.pump_for(Duration::from_millis(20));
    source.close();
    assert!(held(), "a key that stays down is known");
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, letter, None);
    host.pump_until(|| !held(), "a key let go to be known, too");
}

fn a_drag_from_a_second_screen_works_there_and_on_the_first(
    host: &PollLoop,
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
) {
    let mut on_the_first = Receiver::new(host, Manner::Accepts, 5);
    move_to_screen(engine, 1);
    let source = Source::new(host, platform, engine);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 5), 5);
    let there = Receiver::new(host, Manner::Accepts, 5);
    for typed_in in [&there, &on_the_first] {
        escape_cancels_the_drag_and_nobody_else_hears_it(&source, typed_in);
    }
    source.start();
    move_to_screen(engine, 0);
    point_at(engine, OVER_RECEIVER);
    let_go(engine);
    on_the_first.gets_the_file();
    source.is_done(&["ended"]);
    move_to_screen(engine, 1);
    source.press_inside(false);
    move_to_screen(engine, 0);
    point_at(engine, OVER_RECEIVER);
    host.pump_for(Duration::from_millis(20));
    let mut late = Receiver::new(host, Manner::Accepts, 5);
    source.starts_by_itself();
    late.hears("position");
    assert_eq!(late.last_position, OVER_RECEIVER);
    let_go(engine);
    late.gets_the_file();
    source.is_done(&["ended"]);
    move_to_screen(engine, 1);
    a_key_let_go_while_a_drag_has_the_keyboard_is_known(&source, platform);
    source.close();
    a_key_held_as_its_window_closes_is_known_until_let_go(host, platform, engine);
    closing_the_window_mid_drag_ends_the_drag(host, platform, engine, true);
}

pub const SCALED_APP: &str = "a scaled app";

pub fn be_a_scaled_app() {
    let host = Rc::new(PollLoop::default());
    let platform: Rc<dyn Platform> = gpui_linux::attached_linux_platform(host.clone()).unwrap();
    platform.run(Box::new(|| {}));
    let (engine, _) = x11rb::connect(None).expect("an engine's X client");
    let source = Source::new(&host, &platform, &engine);
    source.start();
    point_at(&engine, OVER_NOTHING);
    point_at(&engine, INSIDE_SOURCE);
    source.is_told(&["entered"]);
    assert_eq!(source.at.get(), point(px(100.), px(50.)));
    let_go(&engine);
    source.is_done(&["entered", "pending", "submit", "ended"]);
    a_drags_window_is_gone_after_ten_minutes(&source, &platform.background_executor());
    source.close();
}

fn a_drags_window_is_gone_after_ten_minutes(source: &Source, executor: &gpui::BackgroundExecutor) {
    let mut receiver = Receiver::new(source.host, Manner::Stalls, 5);
    source.drag_over(&mut receiver);
    let_go(source.engine);
    receiver.hears("drop");
    source.is_done(&["ended"]);
    let (window, dropped_at) = (receiver.source, receiver.dropped_at);
    let file = Some(FILE_URI.into());
    let later = |minutes: i64| {
        SECONDS_AHEAD.fetch_add(minutes * 60, Ordering::Relaxed);
        drop(executor.timer(CHECK_INTERVAL));
        source.host.pump_for(2 * CHECK_INTERVAL);
    };
    later(9);
    assert!(exists(source.engine, window));
    assert_eq!(receiver.is_handed(dropped_at), file);
    later(2);
    assert!(
        !exists(source.engine, window),
        "it is gone from the X server"
    );
    assert_eq!(receiver.is_handed(dropped_at), None);
    source.drag_over(&mut receiver);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), file);
    let_go(source.engine);
    receiver.hears("drop");
    source.is_done(&["ended"]);
}

static SECONDS_AHEAD: AtomicI64 = AtomicI64::new(0);

#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(
    clock: libc::clockid_t,
    now: *mut libc::timespec,
) -> libc::c_int {
    let result = unsafe { libc::syscall(libc::SYS_clock_gettime, clock, now) };
    if result == 0 && clock == libc::CLOCK_MONOTONIC {
        unsafe { (*now).tv_sec += SECONDS_AHEAD.load(Ordering::Relaxed) };
    }
    result as libc::c_int
}
